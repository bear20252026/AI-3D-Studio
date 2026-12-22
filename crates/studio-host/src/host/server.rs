//! `studiod` 服务核心：请求分发、会话 / 台账 / 订阅协调、工作进程事件循环。
//!
//! 架构：
//! - `ServiceInner` 持有台账、会话表、订阅注册表与 03 资源确认记录；
//! - 每个会话一个事件循环任务，消费 worker stdout 事件并更新状态缓存 / 订阅 / 台账；
//! - 连接处理器按 NDJSON 逐行读取请求，响应按 `request_id` 返回；订阅连接在
//!   `SubscribeResult` 之后由转发任务推送 `SubscriptionEventEnvelope`；
//! - 后台是唯一写入端：客户端 / 观察窗口断开不取消已提交动作、不停止会话。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::json;
use tokio::sync::{mpsc, oneshot, RwLock};
use thiserror::Error;

use studio_protocol::{
    validate_request, CaptureImage, CaptureParams, CaptureResult, ErrorBody, ErrorCode,
    ErrorDetails, FrameEvent, HelloParams, LoadPhase, Method, MetricsParams, MetricsSnapshot,
    MotionParams, MotionResult, OpenParams, OpenResult, ProjectDigest, ProjectVersion,
    PROTOCOL_VERSION, RequestEnvelope, RequestId, ResponseEnvelope, ResultParams, ServerInfo,
    SessionId, SessionSnapshot, StatusParams, StatusResult, StopParams, StopResult, SubscribeParams,
    SubscribeResult, SubscriptionEventEnvelope, TaskRecord, TaskStatus, Topic, WorkerCapture,
    WorkerCommand, WorkerEvent, WorkerEventEnvelope, WorkerIdentity, WorkerMotion, WorkerOpen,
    WorkerStop, MAX_LINE_BYTES,
};

use super::subscriptions::Subscription;

use crate::assets::{check, ConsentStore};

use super::checkpoint::SessionCheckpoint;
use super::config::HostConfig;
use super::diagnostics::Diagnostics;
use super::discovery::Discovery;
use super::incremental::{key_for_path, DigestCache};
use super::ledger::{Admission, Ledger};
use super::metrics::{atomic_write_json, process_metrics, MetricsCollector};
use super::lock::{LockError, StartupLock};
use super::session::Session;
use super::state_cache::SessionState;
use super::subscriptions::Subscriptions;
use super::time::now_rfc3339;
use super::transport::{Connection, Listener};
use super::worker_process::{WorkerProcess, WorkerSpawnArgs};

/// 抓帧等待超时（worker 未在该时间内回 `capture_done` 即判失败）。
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(30);

/// 会话停止等待 worker 退出超时。
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// 服务启动 / 运行错误。
#[derive(Debug, Error)]
pub enum RunError {
    #[error("启动锁错误: {0}")]
    Lock(#[from] LockError),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("内部错误: {0}")]
    Internal(String),
}

/// 服务内部状态。
pub struct ServiceInner {
    config: HostConfig,
    ledger: Mutex<Ledger>,
    sessions: RwLock<HashMap<SessionId, Arc<Session>>>,
    subs: Arc<Subscriptions>,
    asset_store: Mutex<ConsentStore>,
    task_seq: AtomicU64,
    sub_seq: AtomicU64,
    perf: Arc<MetricsCollector>,
    digest_cache: Mutex<DigestCache>,
    recovery: Mutex<HashMap<String, SessionCheckpoint>>,
    checkpoints_loaded: usize,
    recovered_tasks: usize,
    resumed_generations: AtomicU64,
    last_checkpoint_at: Mutex<Option<String>>,
}

/// 服务句柄。
pub type Service = Arc<ServiceInner>;

impl ServiceInner {
    /// 构造服务（加载本机条款确认记录，准备运行根目录）。
    pub fn new(config: HostConfig) -> Result<Service, RunError> {
        let store = ConsentStore::load(&config.asset_config)
            .map_err(|e| RunError::Internal(format!("加载确认记录失败: {e}")))?;
        std::fs::create_dir_all(&config.run_root)?;
        std::fs::create_dir_all(config.run_root.join("metrics"))?;
        let checkpoints = SessionCheckpoint::load_all(&config.run_root);
        let checkpoints_loaded = checkpoints.len();
        let mut ledger = Ledger::default();
        let mut recovery = HashMap::new();
        let mut recovered_tasks = 0usize;
        let mut last_checkpoint_at: Option<String> = None;
        for cp in checkpoints {
            for entry in cp.requests.iter().cloned() {
                ledger.restore_entry(entry);
                recovered_tasks += 1;
            }
            if last_checkpoint_at.as_deref().map(|cur| cp.updated_at.as_str() > cur).unwrap_or(true) {
                last_checkpoint_at = Some(cp.updated_at.clone());
            }
            recovery.insert(cp.session_id.clone(), cp);
        }
        Ok(Arc::new(Self {
            config,
            ledger: Mutex::new(ledger),
            sessions: RwLock::new(HashMap::new()),
            subs: Arc::new(Subscriptions::default()),
            asset_store: Mutex::new(store),
            task_seq: AtomicU64::new(0),
            sub_seq: AtomicU64::new(0),
            perf: Arc::new(MetricsCollector::new()),
            digest_cache: Mutex::new(DigestCache::default()),
            recovery: Mutex::new(recovery),
            checkpoints_loaded,
            recovered_tasks,
            resumed_generations: AtomicU64::new(0),
            last_checkpoint_at: Mutex::new(last_checkpoint_at),
        }))
    }

    /// 下一个任务号：`task-<n>`。
    pub fn next_task_id(&self) -> String {
        let n = self.task_seq.fetch_add(1, Ordering::Relaxed) + 1;
        format!("task-{n}")
    }

    /// 服务配置。
    pub fn config(&self) -> &HostConfig {
        &self.config
    }

    // —— 请求分发 ——

    /// 处理一条请求信封，返回响应信封。
    pub async fn dispatch(self: &Service, req: RequestEnvelope) -> ResponseEnvelope {
        if let Err(err) = validate_request(&req) {
            return ResponseEnvelope::failure(req.request_id.clone(), err);
        }

        let admission = self.ledger.lock().unwrap().admit(req.clone());
        match admission {
            Admission::Replay(entry) => entry.response.clone().unwrap_or_else(|| {
                Self::replay_from_record(&entry.record)
            }),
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
                            .unwrap()
                            .store_response(request_id.as_str(), response.clone());
                        response
                    }
                    Err(err) => {
                        let response = ResponseEnvelope::failure(request_id.clone(), err);
                        self.ledger
                            .lock()
                            .unwrap()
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
            .unwrap_or_else(|_| ResponseEnvelope::failure(fallback_request_id(), ErrorBody::new(ErrorCode::Internal, "回放失败")))
        } else if let Some(error) = &record.error {
            ResponseEnvelope::failure(fallback_request_id(), error.clone())
        } else {
            ResponseEnvelope::success(fallback_request_id(), record)
                .unwrap_or_else(|_| ResponseEnvelope::failure(fallback_request_id(), ErrorBody::new(ErrorCode::Internal, "回放失败")))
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
                let snapshot = self.metrics(params).await?;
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

    // —— 各方法实现 ——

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

    async fn open(
        self: &Service,
        req: &RequestEnvelope,
        params: OpenParams,
    ) -> Result<OpenResult, ErrorBody> {
        let session_id = req
            .session_id
            .clone()
            .ok_or_else(|| ErrorBody::new(ErrorCode::InvalidArgument, "缺少 session_id"))?;
        self.perf.open_request();
        let digest = self.read_project_digest(&params.project_path)?;

        // 03 资源检查：确认与资源不满足时不启动 worker / 页面。
        {
            let store = self.asset_store.lock().unwrap();
            let report = check(&self.config.asset_config, &params.accepted_consents, &store)
                .map_err(|_| ErrorBody::new(ErrorCode::Internal, "资源检查执行失败"))?;
            if let Some(err) = report.to_protocol_error() {
                return Err(err);
            }
        }

        let mut map = self.sessions.write().await;

        if let Some(session) = map.get(&session_id).cloned() {
            let reuse = {
                let state = session.state.lock().unwrap();
                state.is_active()
                    && state
                        .project
                        .as_ref()
                        .map(|p| p.sha256 == digest.sha256)
                        .unwrap_or(false)
            };
            if reuse {
                self.perf.session_reuse();
                self.perf.worker_reuse();
                let state = session.state.lock().unwrap();
                let task_id = state.open_task_id.clone().unwrap_or_default();
                return Ok(OpenResult {
                    task_id,
                    session_id: session_id.to_string(),
                    generation: state.generation,
                    status: TaskStatus::Running,
                    project: Some(digest),
                });
            }
            let active = session.state.lock().unwrap().is_active();
            if active {
                return Err(ErrorBody::new(
                    ErrorCode::ProjectChanged,
                    "工程内容 / 伴随数据已变更，需要显式重新载入",
                )
                .with_details(ErrorDetails {
                    session_id: Some(session_id.to_string()),
                    ..Default::default()
                }));
            }
            // 故障 / 已停止的旧代次：拆除旧 worker 后以新代次重启。
            drop(map);
            self.teardown_session(&session).await;
            map = self.sessions.write().await;
        } else {
            let busy = map.values().any(|s| s.state.lock().unwrap().is_active());
            if busy {
                return Err(ErrorBody::new(
                    ErrorCode::Busy,
                    "当前已有一个活跃重型场景，等待其完成或显式切换后再试",
                )
                .with_details(ErrorDetails {
                    session_id: Some(session_id.to_string()),
                    ..Default::default()
                }));
            }
        }

        let prev_generation = map
            .get(&session_id)
            .map(|s| s.state.lock().unwrap().generation)
            .or_else(|| {
                let recovery = self.recovery.lock().unwrap();
                recovery
                    .get(session_id.as_str())
                    .filter(|cp| !cp.stopped)
                    .map(|cp| cp.generation)
            })
            .unwrap_or(0);
        let generation = prev_generation + 1;
        if prev_generation > 0 {
            self.resumed_generations.fetch_add(1, Ordering::Relaxed);
        }

        self.ensure_queue_capacity(req.request_id.as_str())?;
        let session = self
            .create_session(session_id.clone(), generation, digest.clone(), &params, req.request_id.as_str())
            .await?;
        map.insert(session_id.clone(), session.clone());

        let task_id = session
            .state
            .lock()
            .unwrap()
            .open_task_id
            .clone()
            .unwrap_or_default();

        Ok(OpenResult {
            task_id,
            session_id: session_id.to_string(),
            generation,
            status: TaskStatus::Queued,
            project: Some(digest),
        })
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
            let cp = self.recovery.lock().unwrap().get(session_id.as_str()).cloned();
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
        let state = session.state.lock().unwrap();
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
            .unwrap()
            .clone()
            .ok_or_else(|| worker_failed("工作进程尚未启动"))?;
        let cmd = WorkerCommand::Motion(WorkerMotion {
            sequence: params.sequence.clone(),
            seed: params.seed,
        });
        // 先登记台账与待配对映射再发送，避免极快的 motion_done 先到而丢失回填。
        self.attach_task(req.request_id.as_str(), &task_id);
        let seq = worker.reserve_seq();
        session.pending.lock().unwrap().insert(seq, task_id.clone());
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
            .unwrap()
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
        session.pending.lock().unwrap().insert(seq, task_id.clone());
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
                    .unwrap()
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
        let state = session.state.lock().unwrap();
        Ok(StopResult {
            session_id: session_id.to_string(),
            generation: state.generation,
            stopped: true,
            stopped_at: state.stopped_at.clone().unwrap_or_else(now_rfc3339),
        })
    }

    fn result(&self, params: ResultParams) -> Result<TaskRecord, ErrorBody> {
        let ledger = self.ledger.lock().unwrap();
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
            ErrorBody::new(ErrorCode::TaskNotFound, "任务号不存在或已被清理")
                .with_details(ErrorDetails {
                    task_id: params.task_id.clone(),
                    ..Default::default()
                })
        })
    }

    /// 订阅：返回响应、订阅句柄与事件接收通道（交给连接处理器转发）。
    pub async fn dispatch_subscribe(
        self: &Service,
        req: RequestEnvelope,
    ) -> Result<(ResponseEnvelope, Arc<Subscription>, mpsc::Receiver<SubscriptionEventEnvelope>), ErrorBody> {
        if let Err(err) = validate_request(&req) {
            return Err(err);
        }
        let admission = self.ledger.lock().unwrap().admit(req.clone());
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

        let sub_id = format!(
            "sub-{}",
            self.sub_seq.fetch_add(1, Ordering::Relaxed) + 1
        );
        let (sub, rx) = self.subs.register(sub_id.clone(), topics.clone());
        let latest = params.include_latest.unwrap_or(false).then(|| {
            session.state.lock().unwrap().snapshot.clone()
        }).flatten();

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
                .unwrap()
                .store_response(req.request_id.as_str(), response.clone());
        }
        Ok((response, sub, rx))
    }

    // —— 会话内部 ——

    async fn require_active(
        self: &Service,
        id: Option<&SessionId>,
    ) -> Result<Arc<Session>, ErrorBody> {
        let id = id
            .cloned()
            .ok_or_else(|| ErrorBody::new(ErrorCode::InvalidArgument, "缺少 session_id"))?;
        let map = self.sessions.read().await;
        let session = map
            .get(&id)
            .cloned()
            .ok_or_else(|| session_not_found(&id))?;
        {
            let state = session.state.lock().unwrap();
            if state.stopped {
                return Err(session_not_found(&id));
            }
            if let Some(fault) = &state.fault {
                return Err(ErrorBody::new(
                    fault.code,
                    format!("会话处于故障状态: {}", fault.message),
                )
                .with_details(ErrorDetails {
                    session_id: Some(id.to_string()),
                    worker: Some(state.worker_identity.clone()),
                    diagnostic_path: fault.diagnostic_path.clone(),
                    ..Default::default()
                }));
            }
        }
        Ok(session)
    }

    fn ensure_queue_capacity(&self, request_id: &str) -> Result<(), ErrorBody> {
        let ledger = self.ledger.lock().unwrap();
        if ledger.active_count_excluding(request_id) >= self.config.queue_capacity {
            self.perf.queue_rejected_full();
            return Err(ErrorBody::new(
                ErrorCode::QueueFull,
                "命令有界队列已满，请稍后重试",
            ));
        }
        self.perf.queue_accepted();
        Ok(())
    }

    fn attach_task(&self, request_id: &str, task_id: &str) {
        self.ledger
            .lock()
            .unwrap()
            .attach_task(request_id, task_id.to_string());
    }

    async fn create_session(
        self: &Service,
        id: SessionId,
        generation: u32,
        digest: ProjectDigest,
        params: &OpenParams,
        request_id: &str,
    ) -> Result<Arc<Session>, ErrorBody> {
        let run_dir = self.config.run_root.join(id.as_str());
        let diagnostics = Arc::new(
            Diagnostics::new(run_dir.clone())
                .map_err(|e| ErrorBody::new(ErrorCode::Internal, format!("诊断目录创建失败: {e}")))?,
        );
        let (events_tx, events_rx) = mpsc::channel(64);
        let session = Session::new(id.clone(), generation, run_dir, diagnostics);
        session.state.lock().unwrap().project = Some(digest);

        let spawn_args = WorkerSpawnArgs {
            session_id: id.to_string(),
            generation,
            run_dir: session.run_dir.clone(),
            worker_command: self.config.worker_command.clone(),
        };
        if generation > 1 {
            self.perf.worker_restart();
        } else {
            self.perf.worker_spawn();
        }
        let worker = WorkerProcess::spawn(
            spawn_args,
            session.diagnostics.clone(),
            events_tx,
        )
        .map_err(|e| {
            ErrorBody::new(
                ErrorCode::WorkerFailed,
                format!("工作进程启动失败: {e}"),
            )
        })?;
        *session.worker.lock().unwrap() = Some(worker.clone());

        let task_id = self.next_task_id();
        session.state.lock().unwrap().open_task_id = Some(task_id.clone());

        let open_cmd = WorkerCommand::Open(WorkerOpen {
            project_path: params.project_path.clone(),
            accepted_consents: params.accepted_consents.clone(),
        });
        // 先关联台账再发送 open，避免极快的 ready 事件先到导致完成回填丢失。
        self.attach_task(request_id, &task_id);
        let seq = worker
            .send_command(open_cmd)
            .await
            .map_err(|e| worker_failed(&format!("open 命令发送失败: {e}")))?;
        session.pending.lock().unwrap().insert(seq, task_id);
        self.persist_checkpoint(&session);

        let svc = self.clone();
        let sess = session.clone();
        tokio::spawn(async move {
            svc.event_loop(sess, events_rx).await;
        });

        Ok(session)
    }

    async fn event_loop(self: &Service, session: Arc<Session>, mut rx: mpsc::Receiver<WorkerEventEnvelope>) {
        while let Some(event) = rx.recv().await {
            self.handle_event(session.clone(), event).await;
        }
        // worker 退出：未显式停止则标记致命故障（代次在重开后递增）。
        let mut state = session.state.lock().unwrap();
        if !state.stopped && !matches!(state.phase, LoadPhase::Fault) {
            state.record_fault(ErrorCode::WorkerFailed, "工作进程退出".to_string(), None, true);
        }
    }

    async fn handle_event(self: &Service, session: Arc<Session>, event: WorkerEventEnvelope) {
        match event.event {
            WorkerEvent::Ready(ready) => {
                let identity = WorkerIdentity {
                    pid: Some(ready.pid),
                    browser_id: Some(ready.browser_id),
                    page_id: Some(ready.page_id),
                    webgl_context_id: Some(ready.webgl_context_id),
                    cloth_process_ids: vec![],
                    load_count: ready.load_count,
                    active_cloth_connections: 0,
                };
                let open_task = session.state.lock().unwrap().open_task_id.clone();
                {
                    let mut state = session.state.lock().unwrap();
                    state.worker_identity = identity;
                    state.phase = ready.phase;
                }
                if let Some(task_id) = open_task {
                    self.ledger.lock().unwrap().complete_success(
                        &task_id,
                        json!({ "phase": serde_json::to_value(ready.phase).unwrap_or(json!(null)) }),
                    );
                }
                if let Some(snap) = session.state.lock().unwrap().snapshot.clone() {
                    self.subs.publish_snapshot(&snap);
                }
                self.persist_checkpoint(&session);
            }
            WorkerEvent::Progress(progress) => {
                session.state.lock().unwrap().phase = progress.phase;
            }
            WorkerEvent::State(state_ev) => {
                let snapshot = state_ev.snapshot;
                session.state.lock().unwrap().apply_snapshot(snapshot.clone());
                self.subs.publish_snapshot(&snapshot);
                self.persist_checkpoint(&session);
            }
            WorkerEvent::CaptureDone(done) => {
                let pair_seq = done.command_seq.unwrap_or(event.seq);
                let task_id = session.take_pending(pair_seq);
                let image = self.assemble_capture_image(&done);
                if let Some(task_id) = &task_id {
                    self.ledger.lock().unwrap().complete_success(
                        task_id,
                        serde_json::to_value(&image).unwrap_or(json!(null)),
                    );
                }
                if let Some(task_id) = task_id.as_deref() {
                    session.resolve_capture_waiter(task_id, image.clone());
                }
                self.subs.publish_frame(&FrameEvent {
                    latest_frame_at: Some(image.metadata.physics_sample_time.clone()),
                    latest_png_path: Some(image.png_path.clone()),
                    snapshot: None,
                });
                {
                    let mut st = session.state.lock().unwrap();
                    st.latest_frame_at = Some(image.metadata.physics_sample_time.clone());
                    st.latest_png_path = Some(image.png_path.clone());
                }
                self.persist_checkpoint(&session);
            }
            WorkerEvent::MotionDone(done) => {
                let pair_seq = done.command_seq.unwrap_or(event.seq);
                let task_id = session.take_pending(pair_seq);
                let result = json!({
                    "ticks": done.ticks,
                    "contact_steps": done.contact_steps,
                    "all_finite": done.all_finite,
                });
                if let Some(task_id) = &task_id {
                    self.ledger.lock().unwrap().complete_success(task_id, result);
                }
                if let Some(snap) = session.state.lock().unwrap().snapshot.clone() {
                    self.subs.publish_snapshot(&snap);
                }
                self.persist_checkpoint(&session);
            }
            WorkerEvent::Fault(fault) => {
                let pending = session.clear_pending();
                for (_, task_id) in pending {
                    let details = ErrorDetails {
                        diagnostic_path: fault.diagnostic_path.clone(),
                        session_id: Some(session.id.to_string()),
                        ..Default::default()
                    };
                    self.ledger.lock().unwrap().complete_failure(
                        &task_id,
                        ErrorBody::new(fault.code, fault.message.clone()).with_details(details),
                    );
                }
                let mut state = session.state.lock().unwrap();
                state.record_fault(
                    fault.code,
                    fault.message.clone(),
                    fault.diagnostic_path.clone(),
                    fault.fatal,
                );
                let error = ErrorBody::new(fault.code, fault.message).with_details(ErrorDetails {
                    session_id: Some(session.id.to_string()),
                    worker: Some(state.worker_identity.clone()),
                    diagnostic_path: fault.diagnostic_path.clone(),
                    ..Default::default()
                });
                drop(state);
                session.fail_all_capture_waiters(error.clone());
                self.subs.publish_fault(
                    session.id.as_str(),
                    session.state.lock().unwrap().generation,
                    error,
                );
                self.persist_checkpoint(&session);
            }
        }
    }

    fn assemble_capture_image(
        &self,
        done: &studio_protocol::worker::CaptureDoneEvent,
    ) -> CaptureImage {
        let metadata_path = PathBuf::from(&done.png_path)
            .with_extension("json")
            .display()
            .to_string();
        CaptureImage {
            png_path: done.png_path.clone(),
            metadata_path,
            width: done.metadata.width,
            height: done.metadata.height,
            sha256: done.metadata.file_sha256.clone(),
            metadata: done.metadata.clone(),
        }
    }

    fn read_project_digest(&self, path: &str) -> Result<ProjectDigest, ErrorBody> {
        let p = Path::new(path);
        if !p.is_file() {
            return Err(ErrorBody::new(
                ErrorCode::InvalidArgument,
                format!("工程文件不存在: {path}"),
            ));
        }
        let (len, modified_ns) = key_for_path(p).map_err(|msg| {
            ErrorBody::new(ErrorCode::InvalidArgument, msg)
        })?;
        if let Some(digest) = self.digest_cache.lock().unwrap().get_fresh(path, len, modified_ns) {
            self.perf.digest_hit();
            return Ok(digest);
        }
        let had_old = self.digest_cache.lock().unwrap().contains(path);
        if had_old {
            self.perf.digest_invalidation();
        }
        self.perf.digest_miss();
        let bytes = std::fs::read(p).map_err(|e| {
            ErrorBody::new(ErrorCode::Internal, format!("工程读取失败: {e}"))
        })?;
        let sha = crate::assets::digest::sha256_hex(&bytes);
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        let project_version = ProjectVersion::from_content_sha256(&sha)
            .map_err(|_| ErrorBody::new(ErrorCode::Internal, "工程摘要非法"))?;
        let digest = ProjectDigest {
            path: path.to_string(),
            name,
            bytes: bytes.len() as u64,
            sha256: sha,
            project_version: Some(project_version),
        };
        self.digest_cache
            .lock()
            .unwrap()
            .insert(path, len, modified_ns, digest.clone());
        Ok(digest)
    }

    /// 保存该会话的检查点（状态快照 + 工程摘要 + 台账结果）。
    fn persist_checkpoint(&self, session: &Arc<Session>) {
        let (
            generation,
            project,
            phase,
            snapshot,
            open_task_id,
            stopped,
            latest_frame_at,
            latest_png_path,
        ) = {
            let st = session.state.lock().unwrap();
            (
                st.generation,
                st.project.clone(),
                st.phase,
                st.snapshot.clone(),
                st.open_task_id.clone(),
                st.stopped,
                st.latest_frame_at.clone(),
                st.latest_png_path.clone(),
            )
        };
        let requests = self.ledger.lock().unwrap().export_session(session.id.as_str());
        let updated_at = now_rfc3339();
        let cp = SessionCheckpoint {
            version: 1,
            session_id: session.id.to_string(),
            generation,
            project,
            phase,
            snapshot,
            open_task_id,
            stopped,
            latest_frame_at,
            latest_png_path,
            updated_at: updated_at.clone(),
            requests,
        };
        let path = SessionCheckpoint::path_for(&self.config.run_root, session.id.as_str());
        if let Err(err) = atomic_write_json(&path, &cp) {
            let _ = session
                .diagnostics
                .append_stderr(&format!("检查点写入失败: {err}"));
        } else {
            *self.last_checkpoint_at.lock().unwrap() = Some(updated_at);
            self.recovery
                .lock()
                .unwrap()
                .insert(session.id.to_string(), cp);
        }
    }

    /// M2：汇总并落盘性能 / 稳定性指标。
    async fn metrics(&self, params: MetricsParams) -> Result<MetricsSnapshot, ErrorBody> {
        let include_tasks = params.include_tasks.unwrap_or(true);
        let limit = params.history_limit.unwrap_or(100).min(1000);
        let (queue, tasks) = {
            let ledger = self.ledger.lock().unwrap();
            let depth = ledger.active_count();
            let queue = self.perf.queue_metrics(
                self.config.queue_capacity,
                depth,
                ledger.peak_depth(),
            );
            let tasks = ledger.task_metrics(include_tasks, limit);
            (queue, tasks)
        };
        let (active_subs, delivered, dropped_slow, dropped_by_topic) = self.subs.stats();
        let subscriptions = studio_protocol::SubscriptionMetrics {
            active: active_subs,
            delivered,
            dropped_slow,
            dropped_by_topic,
        };
        let map = self.sessions.read().await;
        let mut worker_pids = Vec::new();
        for session in map.values() {
            if let Some(worker) = session.worker.lock().unwrap().as_ref() {
                worker_pids.push(worker.pid());
            }
        }
        let process = process_metrics(map.len(), worker_pids, active_subs);
        drop(map);
        let recovered_sessions = {
            let recovery = self.recovery.lock().unwrap();
            recovery.values().filter(|cp| !cp.stopped).count()
        };
        // 锁顺序：recovery 释放后再取 last_checkpoint_at，避免与 persist_checkpoint 相反顺序死锁。
        let last_checkpoint_at = self.last_checkpoint_at.lock().unwrap().clone();
        let recovery = studio_protocol::RecoveryMetrics {
            checkpoints_loaded: self.checkpoints_loaded,
            recovered_sessions,
            recovered_tasks: self.recovered_tasks,
            resumed_generations: self.resumed_generations.load(Ordering::Relaxed),
            last_checkpoint_at,
        };
        let snapshot = self.perf.build_snapshot(
            queue,
            tasks,
            process,
            subscriptions,
            recovery,
        );
        // 落盘失败不应让指标查询失败；错误写入诊断流便于排查。
        if let Err(err) = MetricsCollector::persist(&self.config.run_root, &snapshot) {
            eprintln!("metrics persist failed: {err}");
        }
        Ok(snapshot)
    }

    fn synthetic_snapshot(&self, session_id: &SessionId, state: &SessionState) -> SessionSnapshot {
        SessionSnapshot {
            session_id: session_id.to_string(),
            generation: state.generation,
            worker: state.worker_identity.clone(),
            project: state.project.clone(),
            phase: state.phase,
            collected_at: now_rfc3339(),
            latest_valid_frame_at: state.latest_frame_at.clone(),
            ready_at: None,
            action: None,
            position: None,
            cloth: None,
            stale: true,
            stale_reason: Some("worker_checking_assets".to_string()),
        }
    }

    async fn teardown_session(&self, session: &Arc<Session>) {
        let worker = session.worker.lock().unwrap().take();
        if let Some(worker) = worker {
            let _ = worker
                .send_command(WorkerCommand::Stop(WorkerStop { reason: None }))
                .await;
            let _ = worker.shutdown(STOP_TIMEOUT).await;
        }
        let pending = session.clear_pending();
        for (_, task_id) in pending {
            self.ledger.lock().unwrap().complete_failure(
                &task_id,
                ErrorBody::new(ErrorCode::Internal, "会话已停止"),
            );
        }
        session.state.lock().unwrap().mark_stopped();
        self.persist_checkpoint(session);
    }

    /// 停止全部会话并清理端点 / 发现文件 / 锁。
    pub async fn shutdown_service(self: &Service, config: &HostConfig, lock: &mut StartupLock) {
        let sessions: Vec<Arc<Session>> =
            self.sessions.read().await.values().cloned().collect();
        for session in sessions {
            self.teardown_session(&session).await;
        }
        Discovery::remove(&config.runtime_dir, &config.instance);
        if let Some(path) = config.endpoint.unix_path() {
            let _ = std::fs::remove_file(path);
        }
        lock.release();
    }

    /// 当前会话数。
    pub async fn session_count(&self) -> usize {
        self.sessions.read().await.len()
    }
}

// —— 连接处理器 ——

/// 处理一条控制连接。
pub async fn handle_connection(svc: Service, mut conn: Connection) {
    let mut buf = String::new();
    loop {
        match conn.read_line(&mut buf).await {
            Ok(false) => break,
            Ok(true) => {}
            Err(_) => break,
        }
        let line = buf.trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.len() > MAX_LINE_BYTES as usize {
            let err = ErrorBody::new(ErrorCode::InvalidArgument, "请求行超过单行上限 65536 字节");
            let resp = ResponseEnvelope::failure(fallback_request_id(), err);
            let _ = conn.write_line(&serde_json::to_string(&resp).unwrap_or_default()).await;
            continue;
        }
        let envelope: RequestEnvelope = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => {
                let err = ErrorBody::new(ErrorCode::InvalidArgument, "畸形 JSON 请求");
                let resp = ResponseEnvelope::failure(fallback_request_id(), err);
                let _ = conn.write_line(&serde_json::to_string(&resp).unwrap_or_default()).await;
                continue;
            }
        };

        if envelope.method == Method::Subscribe {
            match svc.dispatch_subscribe(envelope).await {
                Ok((resp, sub, rx)) => {
                    if conn
                        .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                        .await
                        .is_err()
                    {
                        svc.subs.unregister(&sub.id);
                        break;
                    }
                    // 转发任务持有连接；断开即退订。
                    tokio::spawn(async move {
                        forward_events(svc, sub, rx, conn).await;
                    });
                    break;
                }
                Err(err) => {
                    let resp = ResponseEnvelope::failure(
                        fallback_request_id(),
                        err,
                    );
                    let _ = conn.write_line(&serde_json::to_string(&resp).unwrap_or_default()).await;
                }
            }
        } else {
            let resp = svc.dispatch(envelope).await;
            if conn
                .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                .await
                .is_err()
            {
                break;
            }
        }
    }
}

async fn forward_events(
    svc: Service,
    sub: Arc<super::subscriptions::Subscription>,
    mut rx: mpsc::Receiver<SubscriptionEventEnvelope>,
    mut conn: Connection,
) {
    while let Some(event) = rx.recv().await {
        if conn
            .write_line(&serde_json::to_string(&event).unwrap_or_default())
            .await
            .is_err()
        {
            break;
        }
    }
    svc.subs.unregister(&sub.id);
}

fn fallback_request_id() -> RequestId {
    // 畸形 / 超长帧无法解析出 request_id 时使用的占位 ID（格式合法）。
    RequestId::try_from("req-parse-error").unwrap_or_else(|_| unreachable!())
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

fn session_not_found(id: &SessionId) -> ErrorBody {
    ErrorBody::new(ErrorCode::SessionNotFound, format!("会话 {id} 不存在或已停止"))
        .with_details(ErrorDetails {
            session_id: Some(id.to_string()),
            ..Default::default()
        })
}

fn worker_failed(message: &str) -> ErrorBody {
    ErrorBody::new(ErrorCode::WorkerFailed, message)
}

/// 服务启动 / 监听 / 退出清理主流程。
pub async fn run(config: HostConfig) -> Result<(), RunError> {
    let service = ServiceInner::new(config.clone())?;

    let mut lock = StartupLock::acquire(&config.runtime_dir, &config.instance)?;
    let mut listener = Listener::bind(&config.endpoint)?;

    // 就绪握手完成：写发现文件（端点 / PID / 协议版本 / 会话数 / 启动时间）。
    let discovery = Discovery::new(config.endpoint.display(), 0);
    discovery.write(&config.runtime_dir, &config.instance)?;

    #[cfg(unix)]
    let mut sig_term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .ok();
    #[cfg(unix)]
    let mut sig_int = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
        .ok();

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok(conn) => {
                        let svc = service.clone();
                        tokio::spawn(async move { handle_connection(svc, conn).await });
                    }
                    Err(_) => break,
                }
            }
            #[cfg(unix)]
            _ = async {
                if let Some(s) = sig_int.as_mut() { s.recv().await } else { std::future::pending().await }
            } => break,
            #[cfg(unix)]
            _ = async {
                if let Some(s) = sig_term.as_mut() { s.recv().await } else { std::future::pending().await }
            } => break,
        }
    }

    service.shutdown_service(&config, &mut lock).await;
    Ok(())
}
