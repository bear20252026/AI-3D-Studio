//! 会话状态缓存：Rust 侧最近留存的快照、帧引用、worker 身份与故障记录。
//!
//! `status` 直接读取本缓存；浏览器忙于编译 / 着色器时也必须响应。快照过期时
//! `stale = true` 并标注 `stale_reason`，采集时间见 `collected_at`。

use studio_protocol::{ErrorCode, LoadPhase, ProjectDigest, SessionSnapshot, WorkerIdentity};

use super::time::now_rfc3339;

/// 会话故障记录。
#[derive(Debug, Clone)]
pub struct FaultRecord {
    pub code: ErrorCode,
    pub message: String,
    pub diagnostic_path: Option<String>,
    /// 是否致命：致命时代次在重开后递增，旧结果 / 旧帧不得混入。
    pub fatal: bool,
    pub at: String,
}

/// 会话内部状态（受互斥锁保护）。
#[derive(Debug, Clone)]
pub struct SessionState {
    /// 会话代次（u32，从 1 起；未绑定工程为 0）。
    pub generation: u32,
    /// 当前工程摘要（路径 / 字节 / sha256 / project_version）。
    pub project: Option<ProjectDigest>,
    /// 最近一次有效快照。
    pub snapshot: Option<SessionSnapshot>,
    /// 最近有效画面时间（UTC RFC3339）。
    pub latest_frame_at: Option<String>,
    /// 最近画面文件路径。
    pub latest_png_path: Option<String>,
    /// 加载 / 运行阶段。
    pub phase: LoadPhase,
    /// 已显式停止。
    pub stopped: bool,
    /// 停止时间（UTC RFC3339）。
    pub stopped_at: Option<String>,
    /// 最近故障（如有）。
    pub fault: Option<FaultRecord>,
    /// worker 身份（进程 / 浏览器 / 页面 / 上下文 / 布料）。
    pub worker_identity: WorkerIdentity,
    /// 本会话打开任务号（合并复用时返回同一任务）。
    pub open_task_id: Option<String>,
}

impl Default for SessionState {
    fn default() -> Self {
        Self {
            generation: 0,
            project: None,
            snapshot: None,
            latest_frame_at: None,
            latest_png_path: None,
            phase: LoadPhase::Queued,
            stopped: false,
            stopped_at: None,
            fault: None,
            worker_identity: WorkerIdentity::default(),
            open_task_id: None,
        }
    }
}

impl SessionState {
    /// 新建一个活跃会话状态（指定代次）。
    pub fn new(generation: u32) -> Self {
        Self {
            generation,
            ..Default::default()
        }
    }

    /// 会话是否处于活跃重型场景（未停止、未致命故障）。
    pub fn is_active(&self) -> bool {
        !self.stopped && !matches!(self.phase, LoadPhase::Stopped | LoadPhase::Fault)
    }

    /// 记录故障。
    pub fn record_fault(
        &mut self,
        code: ErrorCode,
        message: String,
        diagnostic_path: Option<String>,
        fatal: bool,
    ) {
        self.fault = Some(FaultRecord {
            code,
            message,
            diagnostic_path,
            fatal,
            at: now_rfc3339(),
        });
        if fatal {
            self.phase = LoadPhase::Fault;
        }
    }

    /// 显式停止：记录停止时间与阶段。
    pub fn mark_stopped(&mut self) {
        self.stopped = true;
        self.phase = LoadPhase::Stopped;
        self.stopped_at = Some(now_rfc3339());
    }

    /// 用 worker `state` 事件快照替换缓存。
    pub fn apply_snapshot(&mut self, snapshot: SessionSnapshot) {
        self.generation = snapshot.generation;
        self.phase = snapshot.phase;
        self.worker_identity = snapshot.worker.clone();
        if snapshot.latest_valid_frame_at.is_some() {
            self.latest_frame_at = snapshot.latest_valid_frame_at.clone();
        }
        // worker 快照未携带工程摘要时保留 host 侧已记录的摘要，避免被空值覆盖。
        if snapshot.project.is_some() {
            self.project = snapshot.project.clone();
        }
        self.snapshot = Some(snapshot);
    }
}
