//! host 运行配置解析：实例名、运行目录、端点、运行根目录、worker 命令与队列容量。
//!
//! 解析优先级：显式命令行参数 > 环境变量 > 平台默认值。所有路径仅在本机使用；
//! 本服务不监听公网 / TCP，内部如需临时端口只绑定 `127.0.0.1` 且由 worker 报告。
//!
//! 环境变量（与命令行参数等价，参数优先）：
//!
//! | 变量 | 作用 | 默认 |
//! | --- | --- | --- |
//! | `STUDIO_INSTANCE` | 实例名 | `default` |
//! | `STUDIO_RUNTIME_DIR` | 运行目录（socket / 发现文件 / 锁） | 平台默认目录 |
//! | `STUDIO_ENDPOINT` | 直接指定 Unix socket 路径或 Windows 管道名 | 按实例名推导 |
//! | `STUDIO_RUN_ROOT` | 会话运行 / 诊断根目录 | `work/studio-runs` |

use std::path::{Path, PathBuf};

use super::super::assets::AssetConfig;

/// 本机端点：Unix 域套接字或 Windows 命名管道。
///
/// 控制通道仅允许当前登录用户本机访问：Unix socket 文件权限 `0600`；
/// Windows 管道默认安全属性限定当前用户（真实 ACL 行为未在 Windows 真机验证，
/// 见 `host/README.md` 未测项）。不使用 TCP，不监听公网。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// Unix 域套接字（文件路径）。
    Unix(PathBuf),
    /// Windows 命名管道（`\\.\pipe\...` 形式的管道名）。
    NamedPipe(String),
}

impl Endpoint {
    /// 端点的对外展示串（发现文件 `endpoint` 字段）。
    pub fn display(&self) -> String {
        match self {
            Endpoint::Unix(path) => path.display().to_string(),
            Endpoint::NamedPipe(name) => name.clone(),
        }
    }

    /// 若为 Unix socket，返回文件路径。
    pub fn unix_path(&self) -> Option<&Path> {
        match self {
            Endpoint::Unix(path) => Some(path),
            Endpoint::NamedPipe(_) => None,
        }
    }
}

/// host 服务的完整配置。
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// 实例名（默认 `default`）。
    pub instance: String,
    /// 运行目录：socket / 发现文件 / 启动锁所在目录，权限仅当前用户。
    pub runtime_dir: PathBuf,
    /// 控制通道端点。
    pub endpoint: Endpoint,
    /// 会话运行 / 诊断根目录（PNG、元数据、诊断、worker stderr 落盘处）。
    pub run_root: PathBuf,
    /// 覆盖 worker 启动命令（测试 / 开发用）；`None` 用默认 node worker。
    pub worker_command: Option<Vec<String>>,
    /// 命令有界队列容量（满则 `queue_full`）。
    pub queue_capacity: usize,
    /// 03 资源检查配置（真实本机记录；测试注入临时目录隔离）。
    pub asset_config: AssetConfig,
}

/// 命令行 / 环境覆盖参数（由 CLI 层解析后传入）。
#[derive(Debug, Clone, Default)]
pub struct ConfigOverrides {
    pub instance: Option<String>,
    pub runtime_dir: Option<PathBuf>,
    pub endpoint: Option<String>,
    pub run_root: Option<PathBuf>,
    pub worker_command: Option<Vec<String>>,
    pub queue_capacity: Option<usize>,
    pub asset_config: Option<AssetConfig>,
}

/// 默认命令队列容量。
pub const DEFAULT_QUEUE_CAPACITY: usize = 64;

fn env_var(key: &str) -> Option<String> {
    std::env::var_os(key).map(|v| v.to_string_lossy().into_owned())
}

/// Windows 管道名中的用户段净化：用户名小写，非字母数字替换为 `-`。
#[cfg(windows)]
fn sanitize_user(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// 平台默认运行目录。
fn default_runtime_dir(_instance: &str) -> PathBuf {
    #[cfg(unix)]
    {
        if let Some(xdg) = env_var("XDG_RUNTIME_DIR") {
            let dir = PathBuf::from(xdg).join("ai3d-studio");
            // XDG_RUNTIME_DIR 不可用（如未设目录权限）时回退到 /tmp。
            if dir.is_dir() || std::fs::create_dir_all(&dir).is_ok() {
                return dir;
            }
        }
        let uid = unsafe { libc::getuid() };
        PathBuf::from(format!("/tmp/ai3d-studio-{uid}"))
    }
    #[cfg(windows)]
    {
        let local = env_var("LOCALAPPDATA").unwrap_or_else(|| ".".to_string());
        PathBuf::from(local).join("AI-3D-Studio").join("run")
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = instance;
        PathBuf::from(std::env::temp_dir()).join("ai3d-studio")
    }
}

/// 按覆盖参数、环境变量与平台默认值解析配置。
pub fn resolve(overrides: ConfigOverrides) -> HostConfig {
    let instance = overrides
        .instance
        .clone()
        .or_else(|| env_var("STUDIO_INSTANCE"))
        .unwrap_or_else(|| "default".to_string());

    let runtime_dir = overrides
        .runtime_dir
        .clone()
        .or_else(|| env_var("STUDIO_RUNTIME_DIR").map(PathBuf::from))
        .unwrap_or_else(|| default_runtime_dir(&instance));

    let endpoint = match overrides
        .endpoint
        .clone()
        .or_else(|| env_var("STUDIO_ENDPOINT"))
    {
        Some(raw) => endpoint_from_raw(&raw, &runtime_dir, &instance),
        None => default_endpoint(&runtime_dir, &instance),
    };

    let run_root = overrides
        .run_root
        .clone()
        .or_else(|| env_var("STUDIO_RUN_ROOT").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("work/studio-runs"));

    let queue_capacity = overrides.queue_capacity.unwrap_or(DEFAULT_QUEUE_CAPACITY);

    let asset_config = overrides.asset_config.unwrap_or_default();

    HostConfig {
        instance,
        runtime_dir,
        endpoint,
        run_root,
        worker_command: overrides.worker_command,
        queue_capacity,
        asset_config,
    }
}

/// 把显式端点串解析为 `Endpoint`：含路径分隔符或 `.sock` 视为 Unix socket，
/// 否则按 Windows 管道名处理。
fn endpoint_from_raw(raw: &str, _runtime_dir: &Path, _instance: &str) -> Endpoint {
    let trimmed = raw.trim();
    #[cfg(unix)]
    {
        if trimmed.starts_with('\\') || trimmed.starts_with("\\\\.\\pipe\\") {
            Endpoint::NamedPipe(trimmed.to_string())
        } else {
            Endpoint::Unix(PathBuf::from(trimmed))
        }
    }
    #[cfg(windows)]
    {
        if trimmed.starts_with("\\\\.\\pipe\\") {
            Endpoint::NamedPipe(trimmed.to_string())
        } else if trimmed.contains(std::path::MAIN_SEPARATOR) {
            Endpoint::Unix(PathBuf::from(trimmed))
        } else {
            Endpoint::NamedPipe(named_pipe_name(trimmed, _instance))
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (runtime_dir, instance);
        Endpoint::Unix(PathBuf::from(trimmed))
    }
}

/// 按实例名推导默认端点。
fn default_endpoint(runtime_dir: &Path, instance: &str) -> Endpoint {
    #[cfg(unix)]
    {
        Endpoint::Unix(runtime_dir.join(format!("{instance}.sock")))
    }
    #[cfg(windows)]
    {
        let _ = runtime_dir;
        Endpoint::NamedPipe(named_pipe_name(instance, instance))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = instance;
        Endpoint::Unix(runtime_dir.join("default.sock"))
    }
}

/// 构造 Windows 命名管道名：`\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
#[cfg(windows)]
fn named_pipe_name(instance: &str, fallback_user: &str) -> String {
    let user = env_var("USERNAME").unwrap_or_else(|| fallback_user.to_string());
    let sanitized = sanitize_user(&user);
    format!(r"\\.\pipe\ai3d-studio-{sanitized}-{instance}")
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    #[test]
    fn sanitize_user_lowercases_and_replaces_non_alnum() {
        use super::sanitize_user;
        assert_eq!(sanitize_user("Alice_99"), "alice-99");
        assert_eq!(sanitize_user("张三"), "--");
        assert_eq!(sanitize_user(" 张 三 "), "-----");
    }
}
