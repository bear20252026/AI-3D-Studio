//! 场景加载/导出统一错误类型。

/// 带错误码的场景错误；`code` 稳定字符串便于上层（CLI / commands / viewer）按分支处理。
#[derive(Debug, Clone)]
pub struct SceneError {
    pub code: String,
    pub message: String,
}

impl SceneError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SceneError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for SceneError {}

impl From<std::io::Error> for SceneError {
    fn from(e: std::io::Error) -> Self {
        Self::new("io", e.to_string())
    }
}

impl From<serde_json::Error> for SceneError {
    fn from(e: serde_json::Error) -> Self {
        Self::new("json_invalid", e.to_string())
    }
}
