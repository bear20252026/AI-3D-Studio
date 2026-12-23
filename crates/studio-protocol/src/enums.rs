//! 协议稳定枚举。所有枚举序列化为稳定的 `snake_case` 字符串字面量，
//! 样例与字段表以这些字符串为准；新增取值只能追加，不能改写字面量。

use serde::{Deserialize, Serialize};

/// 请求方法（命令通道）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// 握手 / 服务信息与版本协商。
    Hello,
    /// 打开（或复用）一个工程会话，立即返回任务号与初始状态。
    Open,
    /// 读取 Rust 侧最近状态快照；浏览器忙于编译时也必须响应，过期状态标明采集时间。
    Status,
    /// 提交带动作时序的运动任务。
    Motion,
    /// 在实际渲染完成后抓取无损 PNG，返回文件位置与配套 JSON 元数据。
    Capture,
    /// 显式停止指定会话，关闭页面与工作进程树并等待退出。
    Stop,
    /// 按任务号（或原请求 ID）查询已留存的任务结果。
    Result,
    /// 订阅状态 / 最新帧 / 故障事件（最新值语义，慢客户端丢弃过期展示帧）。
    Subscribe,
    /// M2：读取性能 / 稳定性指标快照（任务耗时、队列、帧、内存与恢复统计）。
    Metrics,
}

impl Method {
    /// 该方法是否要求信封携带 `session_id`。
    pub fn requires_session(&self) -> bool {
        !matches!(self, Method::Hello | Method::Result | Method::Metrics)
    }
}

/// 任务生命周期状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    /// 已入队，等待工作进程接收。
    Queued,
    /// 工作进程正在执行。
    Running,
    /// 成功完成，结果已留存。
    Succeeded,
    /// 失败（原因见错误结构）。
    Failed,
    /// 被取消（客户端断开、任务取消或会话停止）。
    Cancelled,
}

/// 会话加载 / 运行阶段。
///
/// 阶段顺序为提案性进度：`queued → checking_assets → opening_page →
/// creating_materials → first_frame → physics_ready → running`；
/// 任意阶段可进入 `fault`，正常收尾进入 `stopped`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadPhase {
    /// 任务已入队，尚未开始资源检查。
    Queued,
    /// 检查本机授权、资源版本与依赖完整性。
    CheckingAssets,
    /// 正在打开无头浏览器页面。
    OpeningPage,
    /// 正在创建材质 / 着色器。
    CreatingMaterials,
    /// 已完成首次绘制。
    FirstFrame,
    /// 物理（布料 / 碰撞）已就绪并回包。
    PhysicsReady,
    /// 场景运行中。
    Running,
    /// 故障（崩溃、上下文丢失、工作进程退出等）。
    Fault,
    /// 已停止。
    Stopped,
}

/// 协议错误码。字符串字面量为对外契约，不得改写。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// 请求参数缺失、类型错误或取值越界。
    InvalidArgument,
    /// 信封协议版本不受支持。
    ProtocolVersionMismatch,
    /// 缺少用户确认项（条款 / 授权选择），确认前不得继续。
    ConsentRequired,
    /// 缺少必需的本机依赖或资源文件。
    MissingAssets,
    /// 会话 ID 不存在或已停止。
    SessionNotFound,
    /// 会话身份 / 工程内容与预期冲突（如接管了仅端口相同的旧服务）。
    SessionConflict,
    /// 服务繁忙：同一时刻只允许一个重型场景，需等待或显式切换。
    Busy,
    /// 命令有界队列已满。
    QueueFull,
    /// 同一请求 ID 携带了不同的方法 / 会话 / 参数。
    RequestConflict,
    /// 任务号不存在或已被清理。
    TaskNotFound,
    /// 工程内容、伴随数据或资源版本已变更，需要显式重新载入。
    ProjectChanged,
    /// 工作进程异常退出或执行失败。
    WorkerFailed,
    /// WebGL（图形）上下文丢失。
    WebglContextLost,
    /// 常驻服务不可达（未启动 / 管道断开）。
    DaemonUnavailable,
    /// 等待超时。
    Timeout,
    /// 服务端内部错误。
    Internal,
}

impl ErrorCode {
    /// 该错误是否可由调用方稍后原样重试。
    ///
    /// 有副作用操作（motion / open / capture 等）即使错误可重试，
    /// 也必须按原请求 ID 先查结果，禁止盲目重发。
    pub fn retryable_default(&self) -> bool {
        matches!(
            self,
            ErrorCode::Busy
                | ErrorCode::QueueFull
                | ErrorCode::DaemonUnavailable
                | ErrorCode::Timeout
        )
    }

    /// 稳定字符串字面量（对外契约，与 Serde `snake_case` 序列化一致）。
    ///
    /// 不要用 `serde_json::to_string(&code)` 再 `trim_matches('"')` 取码：
    /// 那会把错误码包一层 JSON 双引号，序列化失败时还会回退成带引号的
    /// `"internal"`；此方法直接返回无引号字面量。
    pub fn as_str(&self) -> &'static str {
        match self {
            ErrorCode::InvalidArgument => "invalid_argument",
            ErrorCode::ProtocolVersionMismatch => "protocol_version_mismatch",
            ErrorCode::ConsentRequired => "consent_required",
            ErrorCode::MissingAssets => "missing_assets",
            ErrorCode::SessionNotFound => "session_not_found",
            ErrorCode::SessionConflict => "session_conflict",
            ErrorCode::Busy => "busy",
            ErrorCode::QueueFull => "queue_full",
            ErrorCode::RequestConflict => "request_conflict",
            ErrorCode::TaskNotFound => "task_not_found",
            ErrorCode::ProjectChanged => "project_changed",
            ErrorCode::WorkerFailed => "worker_failed",
            ErrorCode::WebglContextLost => "webgl_context_lost",
            ErrorCode::DaemonUnavailable => "daemon_unavailable",
            ErrorCode::Timeout => "timeout",
            ErrorCode::Internal => "internal",
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 渲染后端标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderBackend {
    Webgl,
    Webgpu,
    Unknown,
}

/// 观察订阅主题。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// 状态快照（最新值语义）。
    State,
    /// 最新画面引用（文件路径与时间戳，不在通道传帧字节）。
    Frame,
    /// 故障事件。
    Fault,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enum_strings_are_stable() {
        assert_eq!(serde_json::to_string(&Method::Open).unwrap(), "\"open\"");
        assert_eq!(serde_json::to_string(&Method::Hello).unwrap(), "\"hello\"");
        assert_eq!(
            serde_json::to_string(&TaskStatus::Succeeded).unwrap(),
            "\"succeeded\""
        );
        assert_eq!(
            serde_json::to_string(&LoadPhase::CheckingAssets).unwrap(),
            "\"checking_assets\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::WebglContextLost).unwrap(),
            "\"webgl_context_lost\""
        );
        assert_eq!(
            serde_json::to_string(&ErrorCode::ConsentRequired).unwrap(),
            "\"consent_required\""
        );
    }

    #[test]
    fn unknown_variant_rejected() {
        assert!(serde_json::from_str::<ErrorCode>("nope").is_err());
        assert!(serde_json::from_str::<LoadPhase>("loading").is_err());
    }

    #[test]
    fn error_code_as_str_matches_serde_and_has_no_quotes() {
        let all = [
            ErrorCode::InvalidArgument,
            ErrorCode::ProtocolVersionMismatch,
            ErrorCode::ConsentRequired,
            ErrorCode::MissingAssets,
            ErrorCode::SessionNotFound,
            ErrorCode::SessionConflict,
            ErrorCode::Busy,
            ErrorCode::QueueFull,
            ErrorCode::RequestConflict,
            ErrorCode::TaskNotFound,
            ErrorCode::ProjectChanged,
            ErrorCode::WorkerFailed,
            ErrorCode::WebglContextLost,
            ErrorCode::DaemonUnavailable,
            ErrorCode::Timeout,
            ErrorCode::Internal,
        ];
        for code in all {
            let literal = code.as_str();
            assert!(!literal.starts_with('"'), "as_str 不得带双引号: {literal}");
            let serialized = serde_json::to_string(&code).unwrap();
            assert_eq!(
                serialized,
                format!("\"{literal}\""),
                "as_str 必须与 Serde 字面量一致"
            );
            assert_eq!(code.to_string(), literal);
        }
    }
}
