//! worker 事件循环：消费子进程 stdout 事件，更新会话状态缓存、订阅推送与台账。
//!
//! 后台是唯一写入端：客户端 / 观察窗口断开不取消已提交动作、不停止会话。

use std::sync::Arc;

use serde_json::json;

use studio_protocol::{
    CaptureImage, ErrorBody, ErrorCode, ErrorDetails, FrameEvent, LoadPhase, WorkerEvent,
    WorkerEventEnvelope, WorkerIdentity,
};

use super::session::Session;
use super::state::ServiceInner;
use super::Service;

impl ServiceInner {
    pub(crate) async fn event_loop(
        self: &Service,
        session: Arc<Session>,
        mut rx: tokio::sync::mpsc::Receiver<WorkerEventEnvelope>,
    ) {
        while let Some(event) = rx.recv().await {
            self.handle_event(session.clone(), event).await;
        }
        // worker 退出：未显式停止则标记致命故障（代次在重开后递增）。
        let mut state = session.state.lock();
        if !state.stopped && !matches!(state.phase, LoadPhase::Fault) {
            state.record_fault(
                ErrorCode::WorkerFailed,
                "工作进程退出".to_string(),
                None,
                true,
            );
        }
    }

    pub(crate) async fn handle_event(
        self: &Service,
        session: Arc<Session>,
        event: WorkerEventEnvelope,
    ) {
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
                let open_task = session.state.lock().open_task_id.clone();
                {
                    let mut state = session.state.lock();
                    state.worker_identity = identity;
                    state.phase = ready.phase;
                }
                if let Some(task_id) = open_task {
                    self.ledger.lock().complete_success(
                        &task_id,
                        json!({ "phase": serde_json::to_value(ready.phase).unwrap_or(json!(null)) }),
                    );
                }
                if let Some(snap) = session.state.lock().snapshot.clone() {
                    self.subs.publish_snapshot(&snap);
                }
                self.persist_checkpoint(&session);
            }
            WorkerEvent::Progress(progress) => {
                session.state.lock().phase = progress.phase;
            }
            WorkerEvent::State(state_ev) => {
                let snapshot = state_ev.snapshot;
                session.state.lock().apply_snapshot(snapshot.clone());
                self.subs.publish_snapshot(&snapshot);
                self.persist_checkpoint(&session);
            }
            WorkerEvent::CaptureDone(done) => {
                let pair_seq = done.command_seq.unwrap_or(event.seq);
                let task_id = session.take_pending(pair_seq);
                let image = self.assemble_capture_image(&done);
                if let Some(task_id) = &task_id {
                    self.ledger.lock().complete_success(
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
                    let mut st = session.state.lock();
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
                    self.ledger.lock().complete_success(task_id, result);
                }
                if let Some(snap) = session.state.lock().snapshot.clone() {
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
                    self.ledger.lock().complete_failure(
                        &task_id,
                        ErrorBody::new(fault.code, fault.message.clone()).with_details(details),
                    );
                }
                let mut state = session.state.lock();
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
                    session.state.lock().generation,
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
        let metadata_path = std::path::PathBuf::from(&done.png_path)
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
}
