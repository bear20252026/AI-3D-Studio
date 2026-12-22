//! 物理 FFI 错误类型。

use std::fmt;

/// Phase 3 物理层错误。
///
/// 设计原则：原生库不可用、轮廓数据非法、FFI 句柄为空或结果含 NaN/Inf 时
/// 全部显式返回错误，绝不回填几何或占位“假数据”。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhysicsError {
    /// 原生 ThreadFit 库未构建/未找到（子模块缺失、平台不支持或 dlopen 失败）。
    NativeUnavailable(String),
    /// `fit_open` 接受的轮廓/物理资产字节非法或不被当前版本识别。
    InvalidProfile(String),
    /// 传给 FFI 的参数非法（层号越界、计数为负、空句柄等）。
    InvalidArgument(String),
    /// FFI 返回空句柄或空指针。
    FfiNull(&'static str),
    /// 实例已关闭后再次调用。
    AlreadyClosed,
    /// 解算结果含 NaN / Inf 等非有限值，按不变量拒绝。
    NonFiniteOutput { layer: i32, reason: String },
    /// 物理线程命令通道已断开。
    ChannelClosed(String),
}

impl fmt::Display for PhysicsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PhysicsError::NativeUnavailable(d) => write!(f, "原生 ThreadFit 库不可用：{d}"),
            PhysicsError::InvalidProfile(d) => write!(f, "物理资产非法：{d}"),
            PhysicsError::InvalidArgument(d) => write!(f, "参数非法：{d}"),
            PhysicsError::FfiNull(s) => write!(f, "FFI 返回空指针：{s}"),
            PhysicsError::AlreadyClosed => write!(f, "物理实例已关闭"),
            PhysicsError::NonFiniteOutput { layer, reason } => {
                write!(f, "第 {layer} 层解算结果非有限值：{reason}")
            }
            PhysicsError::ChannelClosed(d) => write!(f, "物理线程通道断开：{d}"),
        }
    }
}

impl std::error::Error for PhysicsError {}

impl From<PhysicsError> for String {
    fn from(e: PhysicsError) -> Self {
        e.to_string()
    }
}
