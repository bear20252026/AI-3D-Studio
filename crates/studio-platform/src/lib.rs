//! # studio-platform · 跨平台基础设施
//!
//! 不依赖协议 / 会话 / 渲染的底层平台能力，供 host、viewer、script 等上层复用：
//!
//! - [`process`]：当前进程 RSS / 虚拟内存 / 线程数；非 Linux 平台通过 Win32 API
//!   或明确回退值返回，`source` 字段标明取值来源，不静默填 0。
//! - [`fonts`]：按平台发现可用的 CJK 字体文件（Linux Noto / Droid / WQY，
//!   macOS PingFang SC / Hiragino，Windows 微软雅黑 / 黑体 / 宋体）。
//! - [`sandbox`]：脚本子进程沙箱后端抽象（Linux bwrap / unshare / rlimit，
//!   Windows Job Object，其他平台 Unsupported）。

pub mod fonts;
pub mod process;
pub mod sandbox;

pub use process::{current_process_metrics, ProcessMetrics};
pub use fonts::find_cjk_font;
pub use sandbox::{default_backend, SandboxBackend, SandboxKind};
