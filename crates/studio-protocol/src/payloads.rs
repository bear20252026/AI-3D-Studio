//! 各方法的请求参数与响应结果载荷。
//!
//! 信封只固定 `method` 与 `params` 容器；具体参数 / 结果用这里的类型
//! 经 `serde_json` 解析。字段单位与语义见 `PROTOCOL.md`。

use serde::{Deserialize, Serialize};

use crate::capture::CaptureImage;
use crate::enums::TaskStatus;
use crate::error::ErrorBody;
use crate::ids::TargetObjectId;
use crate::state::{ProjectDigest, SessionSnapshot};

/// 调用方客户端信息（握手时可选上报）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
}

/// `hello` 参数：版本协商。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelloParams {
    pub client_protocol_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<ClientInfo>,
}

/// `open` 参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenParams {
    /// 工程路径（`.humanoit`）。
    pub project_path: String,
    /// 工程已载入且内容一致时是否复用；默认 true。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reuse: Option<bool>,
    /// 本次请求接受的确认项 ID（对应 consent_required 中列出的条目）。
    #[serde(default)]
    pub accepted_consents: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<OpenOptions>,
}

/// `open` 附加选项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenOptions {
    /// 初始视角 / 命名机位。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

/// `status` 参数：按需选择附带内容。
///
/// `include` 可取：`state`（默认）、`worker`（进程 / 上下文身份）、
/// `project`（工程摘要）、`frame`（最近有效画面时间）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StatusParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include: Option<Vec<String>>,
}

/// 单个动作时序步骤。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionStep {
    /// 动作名：idle / walk / run / jump / land / turn_left / turn_right。
    pub action: String,
    /// 持续时长（毫秒）。
    pub duration_ms: u64,
    /// 与上一步的混合时长（毫秒，可选）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blend_ms: Option<u64>,
}

/// `motion` 参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionParams {
    pub sequence: Vec<MotionStep>,
    /// 随机种子（可复现物理扰动）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// 执行期间锁定的视角（可选）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
}

/// `capture` 参数。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct CaptureParams {
    /// 视角 / 命名机位；缺省为当前相机。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// 输出宽度（像素）；缺省为原尺寸。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// 输出高度（像素）；缺省为原尺寸。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// 目标对象 ID 列表。M1 缺省为空（表示当前场景全部对象），
    /// 仅预留字段，不实现对象级过滤 / 写入语义；M3 多 AI 编辑时启用。
    #[serde(default)]
    pub target_object_ids: Vec<TargetObjectId>,
}

/// `stop` 参数。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StopParams {
    /// 停止原因（可选，记入诊断）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// `result` 参数：按任务号或原请求 ID 查询留存结果（二者至少其一）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultParams {
    /// 任务号。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// 原请求 ID（响应丢失后凭它回放已存结果）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
}

/// `subscribe` 参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubscribeParams {
    /// 主题：`state` / `frame` / `fault`。
    pub topics: Vec<String>,
    /// 订阅建立后是否立即推送一次当前最新快照。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_latest: Option<bool>,
}

// —— 结果载荷 ——

/// `hello` 结果：服务端信息与版本协商结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    pub protocol_version: u32,
    pub server_version: String,
    /// 命令通道单行最大字节数。
    pub max_line_bytes: u32,
    /// 能力标识（如 `capture-png`、`subscribe`、`worker-nodepipe`）。
    pub capabilities: Vec<String>,
    pub session_count: u32,
}

/// `open` 结果：立即返回任务号与初始状态。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenResult {
    pub task_id: String,
    pub session_id: String,
    pub generation: u32,
    pub status: TaskStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDigest>,
}

/// `status` 结果：最近状态快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatusResult {
    pub session_id: String,
    pub generation: u32,
    pub snapshot: SessionSnapshot,
    /// 快照是否过期（与快照内 `stale` 同步，便于顶层判断）。
    pub stale: bool,
    pub collected_at: String,
}

/// `motion` 结果：任务已受理。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MotionResult {
    pub task_id: String,
    pub status: TaskStatus,
    pub sequence: Vec<MotionStep>,
}

/// `capture` 结果：图片引用与元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureResult {
    pub task_id: String,
    pub status: TaskStatus,
    pub image: CaptureImage,
}

/// `stop` 结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopResult {
    pub session_id: String,
    pub generation: u32,
    pub stopped: bool,
    pub stopped_at: String,
}

/// 留存的任务记录（`result` 查询返回）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRecord {
    pub task_id: String,
    pub status: TaskStatus,
    pub submitted_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

/// `subscribe` 结果：订阅句柄与可选最新快照。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscribeResult {
    pub subscription_id: String,
    pub topics: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<SessionSnapshot>,
}
