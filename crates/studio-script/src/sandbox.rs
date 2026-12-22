//! 脚本沙箱后端选择（对齐 [`studio_platform::SandboxBackend`]）。
//!
//! Linux 运行时仍由 `bwrap` / `unshare` / `rlimit` 探针决定实际命名空间等级；
//! 这里只提供平台默认后端的稳定名称与说明，写入策略摘要与诊断输出。

/// 当前平台默认沙箱后端名称（写入 `PolicySummary.mechanism`）。
pub fn backend_name() -> &'static str {
    studio_platform::default_backend().name()
}
