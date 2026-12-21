//! 发现文件：`<runtime>/<instance>.json`，记录存活服务的端点与身份。
//!
//! 仅在服务监听器绑定成功、就绪握手完成后写入；退出时删除（仅删自己拥有的）。
//! 客户端 / 观察窗口凭发现文件定位端点；发现文件缺失或身份 / 协议版本不符时，
//! 不得接管仅路径 / 端口同名的旧服务。

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use studio_protocol::PROTOCOL_VERSION;

use super::time::now_rfc3339;

/// 发现文件内容。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Discovery {
    /// 控制通道端点（Unix socket 路径或 Windows 管道名）。
    pub endpoint: String,
    /// 服务进程 PID。
    pub pid: u32,
    /// 协议版本。
    pub protocol_version: u32,
    /// 当前会话数。
    pub session_count: u32,
    /// 服务启动时间（UTC RFC3339）。
    pub started_at: String,
}

impl Discovery {
    /// 构造当前服务发现记录。
    pub fn new(endpoint: String, session_count: u32) -> Self {
        Self {
            endpoint,
            pid: std::process::id(),
            protocol_version: PROTOCOL_VERSION,
            session_count,
            started_at: now_rfc3339(),
        }
    }

    /// 发现文件路径。
    pub fn path(runtime_dir: &std::path::Path, instance: &str) -> PathBuf {
        runtime_dir.join(format!("{instance}.json"))
    }

    /// 原子写入发现文件（先写临时文件再重命名）。
    pub fn write(&self, runtime_dir: &std::path::Path, instance: &str) -> std::io::Result<()> {
        let path = Self::path(runtime_dir, instance);
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(self)?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// 读取发现文件；不存在或损坏返回 `None`。
    pub fn read(runtime_dir: &std::path::Path, instance: &str) -> Option<Self> {
        let path = Self::path(runtime_dir, instance);
        let text = fs::read_to_string(path).ok()?;
        serde_json::from_str::<Self>(text.trim()).ok()
    }

    /// 删除发现文件（退出清理时调用）。
    pub fn remove(runtime_dir: &std::path::Path, instance: &str) {
        let _ = fs::remove_file(Self::path(runtime_dir, instance));
    }

    /// 身份 / 协议版本是否与本服务匹配（用于拒绝接管旧服务）。
    pub fn matches_current(&self, endpoint: &str) -> bool {
        self.protocol_version == PROTOCOL_VERSION && self.endpoint == endpoint
    }
}
