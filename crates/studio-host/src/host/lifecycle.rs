//! 会话与服务生命周期：构造、会话打开 / 复用 / 拆除、检查点持久化、恢复摘要、
//! 关闭清理。请求分发与事件处理见 [`super::rpc`] / [`super::events`]。

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use studio_protocol::{
    ErrorBody, ErrorCode, ErrorDetails, OpenParams, OpenResult, ProjectDigest, ProjectVersion,
    SessionId, SessionSnapshot, TaskStatus, WorkerCommand, WorkerOpen, WorkerStop,
};

use super::checkpoint::SessionCheckpoint;
use super::config::HostConfig;
use super::diagnostics::Diagnostics;
use super::discovery::Discovery;
use super::incremental::{key_for_path, DigestCache};
use super::ledger::Ledger;
use super::lock::StartupLock;
use super::metrics::{atomic_write_json, MetricsCollector};
use super::session::Session;
use super::state_cache::SessionState;
use super::subscriptions::Subscriptions;
use super::time::now_rfc3339;
use super::worker_process::{WorkerProcess, WorkerSpawnArgs};
use super::Service;
use crate::assets::{check, ConsentStore};

use super::state::ServiceInner;

/// 会话停止等待 worker 退出超时。
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

impl ServiceInner {
    /// 构造服务（加载本机条款确认记录，准备运行根目录）。
    pub fn new(config: HostConfig) -> Result<Service, super::bootstrap::RunError> {
        let store = ConsentStore::load(&config.asset_config)
            .map_err(|e| super::bootstrap::RunError::Internal(format!("加载确认记录失败: {e}")))?;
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
            if last_checkpoint_at
                .as_deref()
                .map(|cur| cp.updated_at.as_str() > cur)
                .unwrap_or(true)
            {
                last_checkpoint_at = Some(cp.updated_at.clone());
            }
            recovery.insert(cp.session_id.clone(), cp);
        }
        Ok(Arc::new(Self {
            config,
            ledger: parking_lot::Mutex::new(ledger),
            sessions: tokio::sync::RwLock::new(HashMap::new()),
            subs: Arc::new(Subscriptions::default()),
            asset_store: parking_lot::Mutex::new(store),
            task_seq: AtomicU64::new(0),
            sub_seq: AtomicU64::new(0),
            perf: Arc::new(MetricsCollector::new()),
            digest_cache: parking_lot::Mutex::new(DigestCache::default()),
            recovery: parking_lot::Mutex::new(recovery),
            checkpoints_loaded,
            recovered_tasks,
            resumed_generations: AtomicU64::new(0),
            last_checkpoint_at: parking_lot::Mutex::new(last_checkpoint_at),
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

    /// 当前会话数。
    pub async fn session_count(&self) -> usize {
        self.sessions.read().await.len()
    }

    /// 取出活跃会话；已停止 / 故障则返回对应错误。
    pub(crate) async fn require_active(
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
            .ok_or_else(|| super::rpc::session_not_found(&id))?;
        {
            let state = session.state.lock();
            if state.stopped {
                return Err(super::rpc::session_not_found(&id));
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

    pub(crate) fn ensure_queue_capacity(&self, request_id: &str) -> Result<(), ErrorBody> {
        let ledger = self.ledger.lock();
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

    pub(crate) fn attach_task(&self, request_id: &str, task_id: &str) {
        self.ledger
            .lock()
            .attach_task(request_id, task_id.to_string());
    }

    /// 打开（或复用）工程会话。
    pub(crate) async fn open(
        self: &Service,
        req: &studio_protocol::RequestEnvelope,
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
            let store = self.asset_store.lock();
            let report = check(&self.config.asset_config, &params.accepted_consents, &store)
                .map_err(|_| ErrorBody::new(ErrorCode::Internal, "资源检查执行失败"))?;
            if let Some(err) = report.to_protocol_error() {
                return Err(err);
            }
        }

        let mut map = self.sessions.write().await;

        if let Some(session) = map.get(&session_id).cloned() {
            let reuse = {
                let state = session.state.lock();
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
                let state = session.state.lock();
                let task_id = state.open_task_id.clone().unwrap_or_default();
                return Ok(OpenResult {
                    task_id,
                    session_id: session_id.to_string(),
                    generation: state.generation,
                    status: TaskStatus::Running,
                    project: Some(digest),
                });
            }
            let active = session.state.lock().is_active();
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
            let busy = map.values().any(|s| s.state.lock().is_active());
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
            .map(|s| s.state.lock().generation)
            .or_else(|| {
                let recovery = self.recovery.lock();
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
            .create_session(
                session_id.clone(),
                generation,
                digest.clone(),
                &params,
                req.request_id.as_str(),
            )
            .await?;
        map.insert(session_id.clone(), session.clone());

        let task_id = session.state.lock().open_task_id.clone().unwrap_or_default();

        Ok(OpenResult {
            task_id,
            session_id: session_id.to_string(),
            generation,
            status: TaskStatus::Queued,
            project: Some(digest),
        })
    }

    /// 创建会话、拉起 worker 并启动事件循环任务。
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
        let (events_tx, events_rx) = tokio::sync::mpsc::channel(64);
        let session = Session::new(id.clone(), generation, run_dir, diagnostics);
        session.state.lock().project = Some(digest);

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
        *session.worker.lock() = Some(worker.clone());

        let task_id = self.next_task_id();
        session.state.lock().open_task_id = Some(task_id.clone());

        let open_cmd = WorkerCommand::Open(WorkerOpen {
            project_path: params.project_path.clone(),
            accepted_consents: params.accepted_consents.clone(),
        });
        // 先关联台账再发送 open，避免极快的 ready 事件先到导致完成回填丢失。
        self.attach_task(request_id, &task_id);
        let seq = worker
            .send_command(open_cmd)
            .await
            .map_err(|e| super::rpc::worker_failed(&format!("open 命令发送失败: {e}")))?;
        session.pending.lock().insert(seq, task_id);
        self.persist_checkpoint(&session);

        let svc = self.clone();
        let sess = session.clone();
        tokio::spawn(async move {
            svc.event_loop(sess, events_rx).await;
        });

        Ok(session)
    }

    /// 拆除会话：停止 worker、结清待配对任务、标记停止并落检查点。
    pub(crate) async fn teardown_session(&self, session: &Arc<Session>) {
        let worker = session.worker.lock().take();
        if let Some(worker) = worker {
            let _ = worker
                .send_command(WorkerCommand::Stop(WorkerStop { reason: None }))
                .await;
            let _ = worker.shutdown(STOP_TIMEOUT).await;
        }
        let pending = session.clear_pending();
        for (_, task_id) in pending {
            self.ledger.lock().complete_failure(
                &task_id,
                ErrorBody::new(ErrorCode::Internal, "会话已停止"),
            );
        }
        session.state.lock().mark_stopped();
        self.persist_checkpoint(session);
    }

    /// 读取工程摘要（带缓存；内容 / 修改时间变化即失效）。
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
        if let Some(digest) = self.digest_cache.lock().get_fresh(path, len, modified_ns) {
            self.perf.digest_hit();
            return Ok(digest);
        }
        let had_old = self.digest_cache.lock().contains(path);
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
            .insert(path, len, modified_ns, digest.clone());
        Ok(digest)
    }

    /// 保存该会话的检查点（状态快照 + 工程摘要 + 台账结果）。
    pub(crate) fn persist_checkpoint(&self, session: &Arc<Session>) {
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
            let st = session.state.lock();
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
        let requests = self.ledger.lock().export_session(session.id.as_str());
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
            *self.last_checkpoint_at.lock() = Some(updated_at);
            self.recovery.lock().insert(session.id.to_string(), cp);
        }
    }

    /// 状态缓存缺失时构造的合成快照（标注 stale）。
    pub(crate) fn synthetic_snapshot(&self, session_id: &SessionId, state: &SessionState) -> SessionSnapshot {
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
}
