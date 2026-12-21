//! M1-03 资源模块错误类型。
//!
//! 对外协议错误由 `studio_protocol::ErrorBody` 承载；本模块错误用于库内部，
//! 由 M1-05 宿主映射为 `consent_required` / `missing_assets` / `internal` 等协议错误码。

/// 准备 / 补齐流程的可注入错误。
#[derive(Debug, Clone)]
pub enum ProvisionError {
    /// 命令执行失败。
    Command(String),
    /// 校验未通过。
    VerifyFailed(String),
    /// 资源来源不受 policy 允许。
    PolicyDenied(String),
    /// 其他准备失败。
    Other(String),
}

impl std::fmt::Display for ProvisionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProvisionError::Command(m) => write!(f, "命令执行失败：{m}"),
            ProvisionError::VerifyFailed(m) => write!(f, "校验未通过：{m}"),
            ProvisionError::PolicyDenied(m) => write!(f, "资源来源不受 policy 允许：{m}"),
            ProvisionError::Other(m) => write!(f, "其他：{m}"),
        }
    }
}

/// 资源模块错误。
#[derive(Debug)]
pub enum AssetError {
    /// 清单解析失败。
    ManifestParse(String),
    /// 清单 / 条款文件缺失。
    MissingInput(String),
    /// IO 错误。
    Io(std::io::Error),
    /// 状态文件解析失败。
    StateParse(String),
    /// 离线模式下不允许准备 / 补齐外部资源。
    OfflineUnavailable(String),
    /// 准备流程失败。
    Provision(ProvisionError),
    /// 非交互环境（缺少 TTY），不能代替用户确认条款。
    NotInteractive,
    /// 内部错误。
    Internal(String),
}

impl std::fmt::Display for AssetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssetError::ManifestParse(m) => write!(f, "清单解析失败：{m}"),
            AssetError::MissingInput(m) => write!(f, "清单 / 条款文件缺失：{m}"),
            AssetError::Io(e) => write!(f, "IO 错误：{e}"),
            AssetError::StateParse(m) => write!(f, "状态文件解析失败：{m}"),
            AssetError::OfflineUnavailable(m) => {
                write!(f, "离线模式下不允许准备 / 补齐外部资源：{m}")
            }
            AssetError::Provision(e) => write!(f, "准备流程失败：{e}"),
            AssetError::NotInteractive => write!(f, "非交互环境（缺少 TTY），不能代替用户确认条款"),
            AssetError::Internal(m) => write!(f, "内部错误：{m}"),
        }
    }
}

impl std::error::Error for AssetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AssetError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AssetError {
    fn from(e: std::io::Error) -> Self {
        AssetError::Io(e)
    }
}

impl From<ProvisionError> for AssetError {
    fn from(e: ProvisionError) -> Self {
        AssetError::Provision(e)
    }
}
