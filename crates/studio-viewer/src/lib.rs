//! M1-08 原生观察窗口（egui / eframe 基线）。
//!
//! 只通过 studiod 的本地 IPC 订阅既有会话（`subscribe`），不发送 `open` /
//! `motion` / `stop`，不启动第二套游戏页面或渲染器。窗口关闭只释放本进程的
//! 订阅连接，后台会话继续推进；重连后读取最新快照与帧引用。
//!
//! 首次启动页复用 M1-03 的 `AssetConfig` / `status_view` 展示每项资源的来源、
//! 条款摘要、本机确认记录与资源检查状态；确认本身仍由终端交互入口完成，
//! 本窗口只读展示，不代替用户接受条款。

pub mod app;
pub mod client;
pub mod dock;
pub mod model;
pub mod scene_bridge;
pub mod viewport;

pub use app::{ViewerApp, ViewerConfig};
pub use client::{connect_viewer, ViewerClient, ViewerError};
pub use model::{LatestMailbox, LatestUpdates};
