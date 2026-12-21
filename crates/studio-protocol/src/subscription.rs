//! 观察订阅协议（host → 客户端 / 观察窗口）。
//!
//! 订阅采用最新值语义：慢客户端可跳过过期展示帧；离线验证按请求
//! 完整留存任务结果。事件信封携带 `subscription_id`、单调递增 `seq`
//! 与 UTC 时间戳。帧事件只引用文件路径与时间，不在通道传帧字节。

use serde::{Deserialize, Serialize};

use crate::error::ErrorBody;
use crate::state::SessionSnapshot;

/// 状态快照事件（最新快照）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SnapshotEvent {
    pub snapshot: SessionSnapshot,
}

/// 最新帧事件：引用最近有效画面，不携带图像字节。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameEvent {
    /// 最近有效画面时间（UTC RFC3339）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_frame_at: Option<String>,
    /// 最近画面文件路径（如已落盘）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_png_path: Option<String>,
    /// 可选附带同刻快照。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SessionSnapshot>,
}

/// 故障事件：会话 / 代次 + 结构化错误。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeFaultEvent {
    pub session_id: String,
    pub generation: u32,
    pub error: ErrorBody,
}

/// 订阅事件（标签 `topic`，载荷置于 `payload`）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "topic", content = "payload", rename_all = "snake_case")]
pub enum SubscriptionEvent {
    State(SnapshotEvent),
    Frame(FrameEvent),
    Fault(SubscribeFaultEvent),
}

/// 订阅事件信封。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionEventEnvelope {
    pub subscription_id: String,
    pub seq: u64,
    pub at: String,
    #[serde(flatten)]
    pub event: SubscriptionEvent,
}
