#![allow(clippy::result_large_err)]
//! # studio-host · 常驻服务宿主
//!
//! M1-05 交付 `studiod`：启动锁与就绪握手、本机 IPC（Unix socket / Windows
//! 命名管道）、工作进程管理、有界任务队列、结果留存、状态快照与观察订阅。
//!
//! - [`assets`]：M1-03 本机资源检查、条款确认记录与可注入准备流程（只读校验，
//!   无头 / 非交互调用不能代替用户接受条款）。
//! - [`host`]：M1-05 常驻服务实现。协议类型复用 `studio-protocol`。

pub mod assets;
pub mod host;
