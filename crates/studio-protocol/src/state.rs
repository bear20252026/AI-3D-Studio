//! 会话状态快照类型。
//!
//! `status` 直接读取 Rust 侧最近留存的状态：浏览器忙于材质 / 着色器编译时
//! 也必须响应；状态可能过期，此时 `stale = true` 并标明 `stale_reason`
//! 与采集时间 `collected_at`。
//!
//! 单位约定：坐标与高度为米（m）；时长为毫秒（ms）；时间为 UTC RFC3339。

use serde::{Deserialize, Serialize};

use crate::enums::LoadPhase;
use crate::ids::ProjectVersion;

/// 工程摘要：路径、名称、字节数、SHA-256 与工程版本。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDigest {
    /// 请求时使用的工程路径（相对工作区或绝对路径，按调用原样记录）。
    pub path: String,
    /// 工程名称（文件名或展示名）。
    pub name: String,
    /// 工程字节数。
    pub bytes: u64,
    /// 工程字节的 SHA-256（小写十六进制）。
    pub sha256: String,
    /// 工程版本标识（`pv1:<sha256>`）。M1 起后端必须回填；
    /// 缺省仅用于兼容旧客户端 / 旧样例解析。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_version: Option<ProjectVersion>,
}

/// 角色位置（米，米制坐标；轴向与局部空间约定见 `PROTOCOL.md`）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// 离地 / 起跳高度（米）。
    pub height: f64,
}

/// 当前动作信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionInfo {
    /// 动作名（idle / walk / run / jump / land / turn_left / turn_right …）。
    pub name: String,
    /// 当前动作帧号（如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    /// 动作开始时间（UTC RFC3339，如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

/// 布料与碰撞统计。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClothStats {
    /// 布料 ticks 累计计数。
    pub ticks: u64,
    /// 接触计算 steps 累计计数。
    pub contact_steps: u64,
    /// 所有网格数值是否有限（非 NaN / Inf）。
    pub all_finite: bool,
}

/// 工作进程 / 浏览器 / 页面 / 图形上下文身份，供 A1 类验收核对复用关系。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct WorkerIdentity {
    /// 工作进程（Node）PID。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// 浏览器实例标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_id: Option<String>,
    /// 页面标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_id: Option<String>,
    /// WebGL 上下文标识。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub webgl_context_id: Option<String>,
    /// 活跃布料（ThreadFit）子进程标识列表。
    #[serde(default)]
    pub cloth_process_ids: Vec<String>,
    /// 本会话工程载入次数（热复用应为 1；崩溃重开后递增）。
    pub load_count: u32,
    /// 当前活跃布料连接数。
    pub active_cloth_connections: u32,
}

/// 会话状态快照（最近一次有效采集）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub session_id: String,
    /// 会话代次（见 `Generation`）。
    pub generation: u32,
    #[serde(default)]
    pub worker: WorkerIdentity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<ProjectDigest>,
    pub phase: LoadPhase,
    /// 本快照采集时间（UTC RFC3339）。
    pub collected_at: String,
    /// 最近一帧有效画面时间（UTC RFC3339；尚无有效画面为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_valid_frame_at: Option<String>,
    /// 场景就绪时间（UTC RFC3339；未就绪为 null）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ready_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<ActionInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<Position>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cloth: Option<ClothStats>,
    /// 快照是否已过期（工作进程忙 / 长时间未回包时为 true）。
    pub stale: bool,
    /// 过期依据说明（如 `worker_unresponsive`、`last_frame_too_old`）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stale_reason: Option<String>,
}
