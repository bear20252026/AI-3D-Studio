//! 脚本子进程沙箱后端抽象。
//!
//! 上层（`studio-script`）只依赖 [`SandboxBackend`] 描述的能力与限制；
//! 具体系统调用由各平台实现：
//!
//! - Linux：`bwrap`（只读根 + 私有挂载 / 网络命名空间）、`unshare`（用户 / 网络 /
//!   挂载命名空间），或仅 `rlimit`（地址空间 / CPU / 文件句柄 / 文件大小）；
//! - Windows：Job Object（内存 / CPU 时间上限、句柄关闭时杀死整棵进程树）；
//! - 其他平台：`Unsupported`，脚本以最小权限直接运行并标注隔离等级。

/// 沙箱后端类别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxKind {
    /// Linux bwrap（只读根、私有挂载 / 网络命名空间）。
    LinuxBwrap,
    /// Linux unshare（用户 / 网络 / 挂载命名空间）。
    LinuxUnshare,
    /// Linux 仅 rlimit（无命名空间，进程级资源上限）。
    LinuxRlimitOnly,
    /// Windows Job Object（作业对象内存 / CPU 上限 + 关闭即杀进程树）。
    WindowsJobObject,
    /// 当前平台无可用 OS 沙箱。
    Unsupported,
}

/// 沙箱后端能力描述。
pub trait SandboxBackend: Send + Sync + std::fmt::Debug {
    /// 后端类别。
    fn kind(&self) -> SandboxKind;
    /// 后端稳定名称（写入策略 / 诊断输出）。
    fn name(&self) -> &'static str;
    /// 限制与未覆盖项说明（供审计与报告引用）。
    fn notes(&self) -> &'static str;
}

macro_rules! backend {
    ($struct:ident, $kind:expr, $name:expr, $notes:expr) => {
        #[derive(Debug)]
        pub struct $struct;
        impl SandboxBackend for $struct {
            fn kind(&self) -> SandboxKind {
                $kind
            }
            fn name(&self) -> &'static str {
                $name
            }
            fn notes(&self) -> &'static str {
                $notes
            }
        }
    };
}

backend!(
    LinuxBwrapBackend,
    SandboxKind::LinuxBwrap,
    "linux-bwrap",
    "bwrap 只读根 + 私有挂载 / 网络命名空间；脚本仍以当前用户身份运行，不替代容器或低权限账户。"
);
backend!(
    LinuxUnshareBackend,
    SandboxKind::LinuxUnshare,
    "linux-unshare",
    "unshare 用户 / 网络 / 挂载命名空间；无 bwrap 时使用，权限分离弱于 bwrap。"
);
backend!(
    LinuxRlimitBackend,
    SandboxKind::LinuxRlimitOnly,
    "linux-rlimit",
    "仅 rlimit 地址空间 / CPU / 句柄 / 文件大小；无命名空间隔离，属于进程级降权。"
);
backend!(
    WindowsJobObjectBackend,
    SandboxKind::WindowsJobObject,
    "windows-job-object",
    "Job Object：JOB_OBJECT_LIMIT_PROCESS_MEMORY / CPU_TIME 上限，JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE 关闭句柄时杀死整棵进程树；不替代低权限账户或容器。Windows 真机行为待验证（见 Phase0 报告未测项）。"
);
backend!(
    UnsupportedBackend,
    SandboxKind::Unsupported,
    "unsupported",
    "当前平台无 OS 沙箱；脚本以最小环境直接运行，隔离等级仅为进程级。"
);

/// 当前平台默认沙箱后端（实际可用性仍由调用方在运行时探测命令 / API）。
pub fn default_backend() -> &'static dyn SandboxBackend {
    #[cfg(target_os = "linux")]
    {
        // bwrap / unshare 是否存在由 studio-script 在运行时探测；这里给出基线类别。
        &LinuxRlimitBackend
    }
    #[cfg(target_os = "windows")]
    {
        &WindowsJobObjectBackend
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        &UnsupportedBackend
    }
}
