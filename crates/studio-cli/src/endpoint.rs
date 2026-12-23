//! 后台服务端点解析。
//!
//! 解析顺序（与 05 host 约定一致）：
//!
//! 1. 显式 `--endpoint` 或环境变量 `STUDIO_ENDPOINT`（直接指定）；
//! 2. 运行目录下的发现文件 `<runtime>/<instance>.json`（字段 `endpoint`）；
//! 3. 默认端点：Unix `<runtime>/<instance>.sock`；
//!    Windows 命名管道 `\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
//!
//! 运行目录：环境变量 `STUDIO_RUNTIME_DIR` 覆盖；Unix 默认
//! `$XDG_RUNTIME_DIR/ai3d-studio`（未设 `XDG_RUNTIME_DIR` 时
//! `/tmp/ai3d-studio-<uid>`）；Windows 默认 `%LOCALAPPDATA%\AI-3D-Studio\run`。
//!
//! 发现文件缺失或不可解析时回退默认端点；连不上由传输层报告
//! `daemon_unavailable`（退出码 3），CLI 本身不 panic。

use std::path::{Path, PathBuf};

use serde::Deserialize;

/// 控制通道端点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// Unix domain socket 路径。
    Unix { path: PathBuf },
    /// Windows 命名管道（完整管道名，如 `\\.\pipe\ai3d-studio-user-default`）。
    NamedPipe { name: String },
}

impl Endpoint {
    /// 解析为 tokio 连接层可用的可读描述（用于诊断，不暴露凭据）。
    pub fn describe(&self) -> String {
        match self {
            Endpoint::Unix { path } => path.display().to_string(),
            Endpoint::NamedPipe { name } => name.clone(),
        }
    }
}

/// 发现文件内容（只取 CLI 需要的字段；其余字段忽略）。
#[derive(Debug, Deserialize)]
struct DiscoveryFile {
    endpoint: Option<String>,
    #[serde(rename = "protocol_version")]
    _protocol_version: Option<u32>,
    #[serde(rename = "session_count")]
    _session_count: Option<u32>,
    #[serde(rename = "started_at")]
    _started_at: Option<String>,
}

/// 运行目录解析结果。
pub fn runtime_dir(_instance: &str) -> PathBuf {
    if let Some(dir) = env_var("STUDIO_RUNTIME_DIR") {
        return PathBuf::from(dir);
    }

    #[cfg(unix)]
    {
        if let Some(xdg) = env_var("XDG_RUNTIME_DIR") {
            let xdg = PathBuf::from(xdg);
            return xdg.join("ai3d-studio");
        }
        let uid = libc_uid();
        PathBuf::from(format!("/tmp/ai3d-studio-{uid}"))
    }

    #[cfg(windows)]
    {
        let local = env_var("LOCALAPPDATA").unwrap_or_else(|| ".".to_string());
        PathBuf::from(local).join("AI-3D-Studio").join("run")
    }
}

#[cfg(unix)]
fn libc_uid() -> u32 {
    // 不引入 libc 依赖：优先读 /proc/self/status 的 Uid 行，其次环境变量。
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("Uid:") {
                return rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(1000);
            }
        }
    }
    std::env::var("UID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1000)
}

fn env_var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// 发现文件路径 `<runtime>/<instance>.json`。
pub fn discovery_path(runtime: &Path, instance: &str) -> PathBuf {
    runtime.join(format!("{instance}.json"))
}

/// 默认端点路径 / 管道名。
pub fn default_endpoint(runtime: &Path, instance: &str) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix {
            path: runtime.join(format!("{instance}.sock")),
        }
    }
    #[cfg(windows)]
    {
        let _ = runtime;
        let user = sanitize_user(&env_var("USERNAME").unwrap_or_else(|| "user".to_string()));
        Endpoint::NamedPipe {
            name: format!(r"\\.\pipe\ai3d-studio-{user}-{instance}"),
        }
    }
}

/// Windows 用户名清洗：小写，非字母数字字符替换为 `-`。
#[cfg(windows)]
fn sanitize_user(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

/// 把一个端点字符串解析为 `Endpoint`。
///
/// 以 `\\.\pipe\` / `\\?\pipe\` 开头视为命名管道；其余视为文件系统路径
/// （Unix socket）。
fn parse_endpoint_string(raw: &str) -> Endpoint {
    let raw = raw.trim();
    if raw.starts_with(r"\\.\pipe\") || raw.starts_with(r"\\?\pipe\") {
        Endpoint::NamedPipe {
            name: raw.to_string(),
        }
    } else {
        Endpoint::Unix {
            path: PathBuf::from(raw),
        }
    }
}

/// 按解析顺序确定端点。
///
/// * `explicit`：`--endpoint` 参数值（已剥离环境变量层）；
/// * `instance`：实例名（环境变量 `STUDIO_INSTANCE`，默认 `default`）。
pub fn resolve(explicit: Option<&str>, instance: &str) -> Endpoint {
    if let Some(raw) = explicit {
        if !raw.is_empty() {
            return parse_endpoint_string(raw);
        }
    }
    if let Some(raw) = env_var("STUDIO_ENDPOINT") {
        return parse_endpoint_string(&raw);
    }

    let runtime = runtime_dir(instance);
    let discovery = discovery_path(&runtime, instance);
    if let Ok(text) = std::fs::read_to_string(&discovery) {
        if let Ok(file) = serde_json::from_str::<DiscoveryFile>(&text) {
            if let Some(endpoint) = file.endpoint.filter(|s| !s.is_empty()) {
                return parse_endpoint_string(&endpoint);
            }
        }
    }

    default_endpoint(&runtime, instance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_endpoint_wins() {
        let ep = resolve(Some("/tmp/custom.sock"), "default");
        assert_eq!(
            ep,
            Endpoint::Unix {
                path: PathBuf::from("/tmp/custom.sock")
            }
        );
    }

    #[cfg(unix)]
    #[test]
    fn default_unix_socket_path_uses_runtime_and_instance() {
        let runtime = PathBuf::from("/tmp/ai3d-studio-1000");
        let ep = default_endpoint(&runtime, "demo");
        assert_eq!(
            ep,
            Endpoint::Unix {
                path: PathBuf::from("/tmp/ai3d-studio-1000/demo.sock")
            }
        );
    }

    #[test]
    fn parses_pipe_name() {
        let ep = parse_endpoint_string(r"\\.\pipe\ai3d-studio-user-default");
        assert!(matches!(ep, Endpoint::NamedPipe { .. }));
    }
}
