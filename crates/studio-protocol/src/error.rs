//! 错误结构：错误码、消息、可重试标记与结构化细节。

use serde::{Deserialize, Serialize};

use crate::enums::ErrorCode;
use crate::state::WorkerIdentity;

/// 响应信封中的错误体。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErrorBody {
    /// 稳定错误码（见 `ErrorCode`）。
    pub code: ErrorCode,
    /// 面向调用者的可读说明（英文或中文均可，不内嵌敏感路径凭据）。
    pub message: String,
    /// 是否建议稍后重试；副作用操作重试前必须先按原请求 ID 查询结果。
    pub retryable: bool,
    /// 结构化细节，按错误码填充。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<ErrorDetails>,
}

/// 错误结构化细节。字段按错误码择一填充，未使用字段留空。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ErrorDetails {
    /// `consent_required`：等待用户确认的条目。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required_consents: Option<Vec<ConsentRequirement>>,
    /// `missing_assets`：缺失或校验不符的资源。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_assets: Option<Vec<AssetRequirement>>,
    /// 关联任务号（如有）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    /// 关联会话 ID（如有）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// 故障时的工作进程 / 页面身份，便于核对。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker: Option<WorkerIdentity>,
    /// 诊断记录文件路径（落盘后的路径，不在通道内传诊断内容）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_path: Option<String>,
    /// `protocol_version_mismatch`：服务端可支持的协议版本列表。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub supported_versions: Option<Vec<u32>>,
}

/// 一项待用户确认的条款 / 授权选择。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConsentRequirement {
    /// 确认项稳定标识（如 `epic-metahuman`、`sora-05-face`、`shadow-blonde-hair`）。
    pub id: String,
    /// 展示标题。
    pub title: String,
    /// 条款 / 用途说明（可离线阅读的条款路径或摘要）。
    pub notice: String,
    /// 来源标识（发行方 / 资源出处）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// 一项缺失或不符的本机资源。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetRequirement {
    /// 资源稳定标识。
    pub id: String,
    /// 资源类别，如 `package` / `face` / `hair` / `runtime`。
    pub kind: String,
    /// 展示标题。
    pub title: String,
    /// 期望的版本 / 大小 / 摘要（如有）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected: Option<String>,
    /// 本机实际发现的情况（如有）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<String>,
}

impl ErrorBody {
    /// 按错误码默认 retryable 构造一个不带细节的错误。
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: code.retryable_default(),
            details: None,
        }
    }

    /// 附加结构化细节。
    pub fn with_details(mut self, details: ErrorDetails) -> Self {
        self.details = Some(details);
        self
    }
}
