//! Windows Job Object 沙箱后端（方案占位；API 绑定待 Windows 真机验证）。
//!
//! ## 计划实现
//!
//! 1. `CreateJobObjectW(NULL, NULL)` 创建作业对象；
//! 2. `SetInformationJobObject` 配置限制：
//!    - `JOB_OBJECT_LIMIT_PROCESS_MEMORY`：按 `policy.memory_mb` 设进程提交内存上限；
//!    - `JOB_OBJECT_LIMIT_CPU_TIME`：按 `policy.timeout_ms` 设 CPU 时间上限；
//!    - `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`：关闭作业句柄时杀死整棵进程树；
//! 3. 子进程 `spawn` 后 `AssignProcessToJobObject(job, child_handle)`；
//! 4. 超时 / 脚本退出时 `CloseHandle`；父进程退出句柄关闭，作业内进程被一并终止。
//!
//! ## 现状与限制
//!
//! 当前仓库在 Linux 构建与测试，无法编译 / 验证 `windows-sys` 绑定；为避免半成品
//! API 调用在 Windows 上编译失败，本模块暂不发起未经验证的系统调用，只保留
//! 后端标识。真实 `windows-sys` 绑定需要在 Windows 工具链上补齐并验证：
//! 句柄生命周期、嵌套作业兼容性、子进程 `breakaway` 行为与内存 / CPU 上限实测。
//!
//! 对应平台抽象见 `studio-platform` 的 [`studio_platform::SandboxBackend`] 与
//! `WindowsJobObjectBackend`。

/// Job Object 后端标识（写入策略摘要）。
#[allow(dead_code)]
pub const BACKEND_NAME: &str = "windows-job-object";

/// 后置绑定的待办说明。
#[allow(dead_code)]
pub const TODO_NOTES: &str =
    "Job Object 内存 / CPU 上限与关闭即杀进程树的 windows-sys 绑定待 Windows 真机验证；当前未做未经验证的 API 调用。";
