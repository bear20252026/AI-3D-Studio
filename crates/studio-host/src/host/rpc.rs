//! 请求分发与各方法 RPC 实现。
//!
//! 连接处理器见 [`super::bootstrap`]；会话生命周期见 [`super::lifecycle`]；
//! worker 事件循环见 [`super::events`]。本模块只做协议方法 → 服务能力的映射，
//! 不直接操作传输句柄。

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tokio::sync::{mpsc, oneshot};

use studio_protocol::{
    validate_request, CaptureParams, CaptureResult, ErrorBody, ErrorCode, ErrorDetails,
    HelloParams, LoadPhase, Method, MetricsParams, MotionParams, MotionResult, OpenParams,
    RequestEnvelope, RequestId, ResponseEnvelope, ResultParams, ServerInfo, SessionId,
    SessionSnapshot, StatusParams, StatusResult, StopParams, StopResult, SubscribeParams,
    SubscribeResult, SubscriptionEventEnvelope, TaskRecord, TaskStatus, Topic, WorkerCapture,
    WorkerCommand, WorkerIdentity, WorkerMotion, MAX_LINE_BYTES, PROTOCOL_VERSION,
};

use super::ledger::Admission;
use super::state::ServiceInner;
use super::subscriptions::Subscription;
use super::Service;

/// 抓帧等待超时（worker 未在该时间内回 `capture_done` 即判失败）。
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);

impl ServiceInner {
    /// 处理一条请求信封，返回响应信封。
    pub async fn dispatch(self: &Service, req: RequestEnvelope) -> ResponseEnvelope {
        if let Err(err) = validate_request(&req) {
            return ResponseEnvelope::failure(req.request_id.clone(), err);
        }

        let admission = self.ledger.lock().admit(req.clone());
        match admission {
            Admission::Replay(entry) => entry
                .response
                .clone()
                .unwrap_or_else(|| Self::replay_from_record(&entry.record)),
            Admission::Conflict => {
                let err = ErrorBody::new(
                    ErrorCode::RequestConflict,
                    "同一 request_id 携带了不同的方法 / 会话 / 参数；请使用新的 request_id 或原样重发",
                )
                .with_details(ErrorDetails {
                    session_id: req.session_id.as_ref().map(|s| s.as_str().to_string()),
                    ..Default::default()
                });
                ResponseEnvelope::failure(req.request_id.clone(), err)
            }
            Admission::New(_) => {
                let request_id = req.request_id.clone();
                let result = self.dispatch_method(&req).await;
                match result {
                    Ok(value) => {
                        let response = match ResponseEnvelope::success(request_id.clone(), &value) {
                            Ok(r) => r,
                            Err(e) => ResponseEnvelope::failure(
                                request_id.clone(),
                                ErrorBody::new(ErrorCode::Internal, format!("响应序列化失败: {e}")),
                            ),
                        };
                        self.ledger
                            .lock()
                            .store_response(request_id.as_str(), response.clone());
                        response
                    }
                    Err(err) => {
                        let response = ResponseEnvelope::failure(request_id.clone(), err);
                        self.ledger
                            .lock()
                            .store_response(request_id.as_str(), response.clone());
                        response
                    }
                }
            }
        }
    }

    fn replay_from_record(record: &TaskRecord) -> ResponseEnvelope {
        if record.status == TaskStatus::Succeeded {
            ResponseEnvelope::success(
                fallback_request_id(),
                &record.result.clone().unwrap_or(json!(null)),
            )
            .unwrap_or_else(|_| {
                ResponseEnvelope::failure(
                    fallback_request_id(),
                    ErrorBody::new(ErrorCode::Internal, "回放失败"),
                )
            })
        } else if let Some(error) = &record.error {
            ResponseEnvelope::failure(fallback_request_id(), error.clone())
        } else {
            ResponseEnvelope::success(fallback_request_id(), record).unwrap_or_else(|_| {
                ResponseEnvelope::failure(
                    fallback_request_id(),
                    ErrorBody::new(ErrorCode::Internal, "回放失败"),
                )
            })
        }
    }

    async fn dispatch_method(
        self: &Service,
        req: &RequestEnvelope,
    ) -> Result<serde_json::Value, ErrorBody> {
        match req.method {
            Method::Hello => {
                let params: HelloParams = req.parse_params()?;
                let info = self.hello(params).await;
                Ok(to_value(&info)?)
            }
            Method::Open => {
                let params: OpenParams = req.parse_params()?;
                let result = self.open(req, params).await?;
                Ok(to_value(&result)?)
            }
            Method::Status => {
                let params: StatusParams = req.parse_params()?;
                let result = self.status(req, params).await?;
                Ok(to_value(&result)?)
            }
            Method::Motion => {
                let params: MotionParams = req.parse_params()?;
                let result = self.motion(req, params).await?;
                Ok(to_value(&result)?)
            }
            Method::Capture => {
                let params: CaptureParams = req.parse_params()?;
                let result = self.capture(req, params).await?;
                Ok(to_value(&result)?)
            }
            Method::Stop => {
                let params: StopParams = req.parse_params()?;
                let result = self.stop(req, params).await?;
                Ok(to_value(&result)?)
            }
            Method::Result => {
                let params: ResultParams = req.parse_params()?;
                let record = self.result(params)?;
                Ok(to_value(&record)?)
            }
            Method::Metrics => {
                let params: MetricsParams = req.parse_params()?;
                let snapshot = self.collect_metrics(params).await?;
                Ok(to_value(&snapshot)?)
            }
            Method::Subscribe => {
                // 订阅需要把事件通道交给连接处理器，单独走 `dispatch_subscribe`。
                Err(ErrorBody::new(
                    ErrorCode::Internal,
                    "subscribe 必须经 dispatch_subscribe 处理",
                ))
            }
        }
    }

    async fn hello(&self, _params: HelloParams) -> ServerInfo {
        let session_count = self.sessions.read().await.len() as u32;
        ServerInfo {
            protocol_version: PROTOCOL_VERSION,
            server_version: env!("CARGO_PKG_VERSION").to_string(),
            max_line_bytes: MAX_LINE_BYTES,
            capabilities: vec![
                "capture-png".to_string(),
                "subscribe".to_string(),
                "worker-nodepipe".to_string(),
                "idempotent-replay".to_string(),
                "project-version".to_string(),
                "target-object-id".to_string(),
                "metrics".to_string(),
                "metrics-persist".to_string(),
                "checkpoint-recovery".to_string(),
                "slow-consumer-metrics".to_string(),
            ],
            session_count,
        }
    }

    async fn status(
        self: &Service,
        req: &RequestEnvelope,
        _params: StatusParams,
    ) -> Result<StatusResult, ErrorBody> {
        let session_id = req
            .session_id
            .clone()
            .ok_or_else(|| ErrorBody::new(ErrorCode::InvalidArgument, "缺少 session_id"))?;
        let map = self.sessions.read().await;
        let Some(session) = map.get(&session_id).cloned() else {
            // host 崩溃 / 重启后：从检查点返回旧代次快照（标记 stale + recovered）。
            let cp = self.recovery.lock().get(session_id.as_str()).cloned();
            if let Some(cp) = cp {
                if !cp.stopped {
                    let mut snap = cp.snapshot.unwrap_or_else(|| SessionSnapshot {
                        session_id: session_id.to_string(),
                        generation: cp.generation,
                        worker: WorkerIdentity::default(),
                        project: cp.project.clone(),
                        phase: LoadPhase::Fault,
                        collected_at: cp.updated_at.clone(),
                        latest_valid_frame_at: cp.latest_frame_at.clone(),
                        ready_at: None,
                        action: None,
                        position: None,
                        cloth: None,
                        stale: true,
                        stale_reason: Some("recovered_from_checkpoint".to_string()),
                    });
                    snap.stale = true;
                    snap.stale_reason = Some("recovered_from_checkpoint".to_string());
                    return Ok(StatusResult {
                        session_id: session_id.to_string(),
                        generation: cp.generation,
                        snapshot: snap.clone(),
                        stale: true,
                        collected_at: cp.updated_at.clone(),
                    });
                }
            }
            return Err(session_not_found(&session_id));
        };
        let state = session.state.lock();
        if state.stopped {
            return Err(session_not_found(&session_id));
        }
        let mut snapshot = state
            .snapshot
            .clone()
            .unwrap_or_else(|| self.synthetic_snapshot(&session_id, &state));
        // 以当前会话阶段为准（故障 / 停止后旧快照不得覆盖当前状态）。
        snapshot.phase = state.phase;
        Ok(StatusResult {
            session_id: session_id.to_string(),
            generation: state.generation,
            snapshot: snapshot.clone(),
            stale: snapshot.stale,
            collected_at: snapshot.collected_at.clone(),
        })
    }

    async fn motion(
        self: &Service,
        req: &RequestEnvelope,
        params: MotionParams,
    ) -> Result<MotionResult, ErrorBody> {
        let session = self.require_active(req.session_id.as_ref()).await?;
        self.ensure_queue_capacity(req.request_id.as_str())?;
        let task_id = self.next_task_id();

        let worker = session
            .worker
            .lock()
            .clone()
            .ok_or_else(|| worker_failed("工作进程尚未启动"))?;
        let cmd = WorkerCommand::Motion(WorkerMotion {
            sequence: params.sequence.clone(),
            seed: params.seed,
        });
        // 先登记台账与待配对映射再发送，避免极快的 motion_done 先到而丢失回填。
        self.attach_task(req.request_id.as_str(), &task_id);
        let seq = worker.reserve_seq();
        session.pending.lock().insert(seq, task_id.clone());
        worker
            .send_command_with_seq(seq, cmd)
            .await
            .map_err(|e| worker_failed(&format!("命令发送失败: {e}")))?;

        Ok(MotionResult {
            task_id,
            status: TaskStatus::Queued,
            sequence: params.sequence,
        })
    }

    async fn capture(
        self: &Service,
        req: &RequestEnvelope,
        params: CaptureParams,
    ) -> Result<CaptureResult, ErrorBody> {
        let session = self.require_active(req.session_id.as_ref()).await?;
        self.ensure_queue_capacity(req.request_id.as_str())?;
        let task_id = self.next_task_id();

        let capture_started = Instant::now();
        self.perf.capture_requested();
        let (tx, rx) = oneshot::channel();
        session.register_capture_waiter(task_id.clone(), tx);

        let worker = session
            .worker
            .lock()
            .clone()
            .ok_or_else(|| worker_failed("工作进程尚未启动"))?;
        let cmd = WorkerCommand::Capture(WorkerCapture {
            view: params.view,
            width: params.width,
            height: params.height,
            target_object_ids: params.target_object_ids,
        });
        self.attach_task(req.request_id.as_str(), &task_id);
        let seq = worker.reserve_seq();
        session.pending.lock().insert(seq, task_id.clone());
        worker
            .send_command_with_seq(seq, cmd)
            .await
            .map_err(|e| worker_failed(&format!("命令发送失败: {e}")))?;

        let image = match tokio::time::timeout(CAPTURE_TIMEOUT, rx).await {
            Ok(Ok(Ok(image))) => image,
            Ok(Ok(Err(err))) => {
                // 故障事件已把 pending 任务记为对应的 fault 错误；这里把同一错误
                // 立即返回给 capture 调用方，而不是继续等待直到 30 秒超时。
                self.perf.capture_failed();
                session.take_pending(seq);
                return Err(err);
            }
            _ => {
                self.perf.capture_failed();
                session.take_pending(seq);
                self.ledger
                    .lock()
                    .complete_failure(&task_id, ErrorBody::new(ErrorCode::Timeout, "抓帧等待超时"));
                return Err(ErrorBody::new(ErrorCode::Timeout, "抓帧等待工作进程超时"));
            }
        };

        self.perf.capture_succeeded(
            capture_started.elapsed(),
            image.metadata.bytes,
            image.png_path.as_str(),
        );
        Ok(CaptureResult {
            task_id,
            status: TaskStatus::Succeeded,
            image,
        })
    }

    async fn stop(
        self: &Service,
        req: &RequestEnvelope,
        _params: StopParams,
    ) -> Result<StopResult, ErrorBody> {
        let session_id = req
            .session_id
            .clone()
            .ok_or_else(|| ErrorBody::new(ErrorCode::InvalidArgument, "缺少 session_id"))?;
        let mut map = self.sessions.write().await;
        let Some(session) = map.remove(&session_id) else {
            return Err(session_not_found(&session_id));
        };
        self.teardown_session(&session).await;
        let state = session.state.lock();
        Ok(StopResult {
            session_id: session_id.to_string(),
            generation: state.generation,
            stopped: true,
            stopped_at: state
                .stopped_at
                .clone()
                .unwrap_or_else(super::time::now_rfc3339),
        })
    }

    fn result(&self, params: ResultParams) -> Result<TaskRecord, ErrorBody> {
        let ledger = self.ledger.lock();
        let record = if let Some(task_id) = &params.task_id {
            ledger.task_record(task_id).cloned()
        } else if let Some(req_id) = &params.request_id {
            ledger.request_record(req_id).cloned()
        } else {
            return Err(ErrorBody::new(
                ErrorCode::InvalidArgument,
                "result.params 必须提供 task_id 或 request_id 之一",
            ));
        };
        record.ok_or_else(|| {
            ErrorBody::new(ErrorCode::TaskNotFound, "任务号不存在或已被清理").with_details(
                ErrorDetails {
                    task_id: params.task_id.clone(),
                    ..Default::default()
                },
            )
        })
    }

    /// 订阅：返回响应、订阅句柄与事件接收通道（交给连接处理器转发）。
    pub async fn dispatch_subscribe(
        self: &Service,
        req: RequestEnvelope,
    ) -> Result<
        (
            ResponseEnvelope,
            Arc<Subscription>,
            mpsc::Receiver<SubscriptionEventEnvelope>,
        ),
        ErrorBody,
    > {
        if let Err(err) = validate_request(&req) {
            return Err(err);
        }
        let admission = self.ledger.lock().admit(req.clone());
        let replay = match admission {
            Admission::Replay(_) => true,
            Admission::Conflict => {
                return Err(ErrorBody::new(
                    ErrorCode::RequestConflict,
                    "同一 request_id 携带了不同的方法 / 会话 / 参数",
                ))
            }
            Admission::New(_) => false,
        };

        let params: SubscribeParams = req.parse_params()?;
        let session_id = req
            .session_id
            .clone()
            .ok_or_else(|| ErrorBody::new(ErrorCode::InvalidArgument, "缺少 session_id"))?;
        let map = self.sessions.read().await;
        let session = map
            .get(&session_id)
            .cloned()
            .ok_or_else(|| session_not_found(&session_id))?;

        let topics: Vec<Topic> = params
            .topics
            .iter()
            .map(|t| parse_topic(t))
            .collect::<Result<Vec<_>, _>>()?;

        let sub_id = format!("sub-{}", self.sub_seq.fetch_add(1, Ordering::Relaxed) + 1);
        let (sub, rx) = self.subs.register(sub_id.clone(), topics.clone());
        let latest = params
            .include_latest
            .unwrap_or(false)
            .then(|| session.state.lock().snapshot.clone())
            .flatten();

        let topics_str = topics
            .iter()
            .map(|t| serde_json::to_string(t).unwrap_or_default())
            .map(|s| s.trim_matches('"').to_string())
            .collect();
        let result = SubscribeResult {
            subscription_id: sub_id,
            topics: topics_str,
            latest,
        };
        let response = ResponseEnvelope::success(req.request_id.clone(), &result)
            .map_err(|e| ErrorBody::new(ErrorCode::Internal, format!("响应序列化失败: {e}")))?;

        if !replay {
            self.ledger
                .lock()
                .store_response(req.request_id.as_str(), response.clone());
        }
        Ok((response, sub, rx))
    }
}

fn to_value<T: Serialize>(value: &T) -> Result<serde_json::Value, ErrorBody> {
    serde_json::to_value(value)
        .map_err(|e| ErrorBody::new(ErrorCode::Internal, format!("响应序列化失败: {e}")))
}

fn parse_topic(value: &str) -> Result<Topic, ErrorBody> {
    match value {
        "state" => Ok(Topic::State),
        "frame" => Ok(Topic::Frame),
        "fault" => Ok(Topic::Fault),
        other => Err(ErrorBody::new(
            ErrorCode::InvalidArgument,
            format!("未知订阅主题: {other}"),
        )),
    }
}

pub(crate) fn session_not_found(id: &SessionId) -> ErrorBody {
    ErrorBody::new(
        ErrorCode::SessionNotFound,
        format!("会话 {id} 不存在或已停止"),
    )
    .with_details(ErrorDetails {
        session_id: Some(id.to_string()),
        ..Default::default()
    })
}

pub(crate) fn worker_failed(message: &str) -> ErrorBody {
    ErrorBody::new(ErrorCode::WorkerFailed, message)
}

/// 畸形 / 超长帧无法解析出 request_id 时使用的占位 ID（格式合法）。
pub(crate) fn fallback_request_id() -> RequestId {
    RequestId::parse_error()
}
