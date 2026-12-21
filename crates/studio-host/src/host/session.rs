//! 会话：状态缓存、worker 句柄、命令序号 → 任务号映射与抓帧等待通道。
//!
//! 一个会话对应一个重型工程；同一时间只允许一个活跃重型场景。会话状态由
//! worker 事件循环更新，命令处理直接读取 Rust 侧最近缓存（加载 / 编译期间
//! 也必须响应，过期状态标注采集时间与原因）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;

use studio_protocol::{CaptureImage, ErrorBody, SessionId};

use super::diagnostics::Diagnostics;
use super::state_cache::SessionState;
use super::worker_process::WorkerProcess;

/// 一个常驻会话。
pub struct Session {
    pub id: SessionId,
    /// 会话内部状态（互斥锁保护）。
    pub state: Mutex<SessionState>,
    /// 当前 worker 进程句柄（如已拉起）。
    pub worker: Mutex<Option<Arc<WorkerProcess>>>,
    /// 会话运行目录（PNG / 元数据 / 诊断 / stderr 日志）。
    pub run_dir: std::path::PathBuf,
    /// 诊断收集器。
    pub diagnostics: Arc<Diagnostics>,
    /// 命令序号 → 任务号（配对 `capture_done` / `motion_done`）。
    pub pending: Mutex<HashMap<u64, String>>,
    /// 抓帧任务等待通道：任务号 → 完成时回传图片引用或结构化失败。
    pub capture_waiters: Mutex<HashMap<String, oneshot::Sender<Result<CaptureImage, ErrorBody>>>>,
}

impl Session {
    /// 新建会话（尚未拉起 worker）。
    pub fn new(
        id: SessionId,
        generation: u32,
        run_dir: std::path::PathBuf,
        diagnostics: Arc<Diagnostics>,
    ) -> Arc<Self> {
        Arc::new(Self {
            id,
            state: Mutex::new(SessionState::new(generation)),
            worker: Mutex::new(None),
            run_dir,
            diagnostics,
            pending: Mutex::new(HashMap::new()),
            capture_waiters: Mutex::new(HashMap::new()),
        })
    }

    /// 取出命令序号对应的任务号并移除映射。
    pub fn take_pending(&self, seq: u64) -> Option<String> {
        self.pending.lock().unwrap().remove(&seq)
    }

    /// 登记抓帧等待通道。
    pub fn register_capture_waiter(
        &self,
        task_id: String,
        tx: oneshot::Sender<Result<CaptureImage, ErrorBody>>,
    ) {
        self.capture_waiters
            .lock()
            .unwrap()
            .insert(task_id, tx);
    }

    /// 完成抓帧任务：取回等待通道并回传图片。
    pub fn resolve_capture_waiter(&self, task_id: &str, image: CaptureImage) {
        if let Some(tx) = self
            .capture_waiters
            .lock()
            .unwrap()
            .remove(task_id)
        {
            let _ = tx.send(Ok(image));
        }
    }

    /// 故障时立即唤醒并失败所有等待中的抓帧，避免客户端空等 30 秒超时。
    pub fn fail_all_capture_waiters(&self, error: ErrorBody) {
        let waiters = std::mem::take(&mut *self.capture_waiters.lock().unwrap());
        for (_, tx) in waiters {
            let _ = tx.send(Err(error.clone()));
        }
    }

    /// 清空待配对映射（故障 / 停止时调用）。
    pub fn clear_pending(&self) -> Vec<(u64, String)> {
        std::mem::take(&mut *self.pending.lock().unwrap())
            .into_iter()
            .collect()
    }
}
