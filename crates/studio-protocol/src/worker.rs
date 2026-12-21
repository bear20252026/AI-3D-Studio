//! host ↔ Node 工作进程逐行 JSON 协议（M1-04 / M1-05 复用）。
//!
//! 通道约定：
//! - 协议消息走工作进程 **stdout**，一行一条 UTF-8 NDJSON；
//! - 诊断日志（浏览器 / Vite / 引擎日志）走 **stderr**，不进入协议流；
//! - 两条流都必须持续排空，互不混用。
//!
//! 命令由 host 发给工作进程；事件由工作进程回给 host。`seq` 单调递增，
//! 用于配对命令与完成事件。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::capture::CaptureMetadata;
use crate::enums::{ErrorCode, LoadPhase, TaskStatus};
use crate::ids::TargetObjectId;
use crate::payloads::MotionStep;
use crate::state::SessionSnapshot;

// —— 命令（host → worker）——

/// `open` 命令载荷：显式传入请求的工程，禁止静默改用内置角色。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerOpen {
    pub project_path: String,
    #[serde(default)]
    pub accepted_consents: Vec<String>,
}

/// `motion` 命令载荷。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerMotion {
    pub sequence: Vec<MotionStep>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
}

/// `capture` 命令载荷。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkerCapture {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// 目标对象 ID（M1 仅透传记录，不实现过滤 / 写入）。
    #[serde(default)]
    pub target_object_ids: Vec<TargetObjectId>,
}

/// `status` 命令载荷（空）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkerStatus {}

/// `stop` 命令载荷。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkerStop {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `shutdown` 命令载荷（空）：请求工作进程退出。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkerShutdown {}

/// 工作进程命令（标签 `command`，载荷置于 `payload`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", content = "payload", rename_all = "snake_case")]
pub enum WorkerCommand {
    Open(WorkerOpen),
    Motion(WorkerMotion),
    Capture(WorkerCapture),
    Status(WorkerStatus),
    Stop(WorkerStop),
    Shutdown(WorkerShutdown),
}

/// 命令信封：`seq` + 命令体。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerCommandEnvelope {
    pub seq: u64,
    #[serde(flatten)]
    pub command: WorkerCommand,
}

// —— 事件（worker → host）——

/// `ready` 事件：工作进程 / 浏览器 / 页面 / 图形上下文已就绪，携带可核查身份。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadyEvent {
    pub pid: u32,
    pub browser_id: String,
    pub page_id: String,
    pub webgl_context_id: String,
    /// 工程载入次数（热复用为 1）。
    pub load_count: u32,
    pub phase: LoadPhase,
}

/// `progress` 事件：加载阶段进度。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub phase: LoadPhase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// 0–100（如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

/// `state` 事件：最近状态快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateEvent {
    pub snapshot: SessionSnapshot,
}

/// `capture_done` 事件：图片文件与元数据已落盘。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureDoneEvent {
    pub png_path: String,
    pub metadata: CaptureMetadata,
    /// 原 `capture` 命令的 seq（用于与 host 待配对任务精确关联；缺省回退事件 seq）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_seq: Option<u64>,
}

/// `motion_done` 事件：运动任务完成，附物理统计。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionDoneEvent {
    pub status: TaskStatus,
    pub ticks: u64,
    pub contact_steps: u64,
    pub all_finite: bool,
    pub finished_at: String,
    /// 原 `motion` 命令的 seq（用于与 host 待配对任务精确关联；缺省回退事件 seq）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_seq: Option<u64>,
}

/// `fault` 事件：故障（崩溃 / 上下文丢失 / 工作进程退出）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FaultEvent {
    pub code: ErrorCode,
    pub message: String,
    /// 诊断记录落盘路径。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_path: Option<String>,
    /// 是否致命（致命时代次将在重开后递增，旧结果不得混入）。
    pub fatal: bool,
}

/// 工作进程事件（标签 `event`，载荷置于 `payload`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", content = "payload", rename_all = "snake_case")]
pub enum WorkerEvent {
    Ready(ReadyEvent),
    Progress(ProgressEvent),
    State(StateEvent),
    CaptureDone(CaptureDoneEvent),
    MotionDone(MotionDoneEvent),
    Fault(FaultEvent),
}

/// 事件信封：`seq`、时间戳 + 事件体。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkerEventEnvelope {
    pub seq: u64,
    pub ts: String,
    #[serde(flatten)]
    pub event: WorkerEvent,
}

impl WorkerCommandEnvelope {
    /// 取命令原始载荷（未定型；实现侧再按命令类型解析）。
    pub fn raw_payload(&self) -> Value {
        serde_json::to_value(&self.command).unwrap_or(Value::Null)
    }
}
