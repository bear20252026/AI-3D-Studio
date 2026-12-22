//! M1-05 host 常驻服务：本机 IPC、启动锁 / 发现、会话与工作进程管理、
//! 有界命令队列、台账回放、状态缓存、观察订阅与诊断落盘。
//!
//! 模块划分：
//!
//! | 模块 | 职责 |
//! | --- | --- |
//! | [`config`] | 实例名 / 运行目录 / 端点 / 运行根目录 / worker 命令 / 队列容量解析 |
//! | [`lock`] | 启动锁：独占创建、陈旧锁回收、双开检测 |
//! | [`discovery`] | 发现文件：端点 / PID / 协议版本 / 会话数 / 启动时间 |
//! | [`transport`] | 本机 IPC 监听与连接（Unix socket / Windows 命名管道） |
//! | [`ledger`] | 请求指纹台账、幂等回放、任务记录留存 |
//! | [`state_cache`] | 会话状态快照 / 帧引用 / 身份 / 故障缓存 |
//! | [`subscriptions`] | 订阅注册表、最新值语义、有界队列与慢消费者丢弃 |
//! | [`worker_process`] | worker 子进程拉起、stdout 事件 / stderr 诊断双流排空 |
//! | [`session`] | 会话状态、命令序号 → 任务号映射、抓帧等待通道 |
//! | [`diagnostics`] | 故障诊断 JSON 与 worker stderr 日志落盘 |
//! | [`server`] | 服务核心：请求分发、事件循环、监听 / 退出清理主流程 |
//! | [`time`] | UTC RFC3339 时间戳辅助 |

pub mod checkpoint;
pub mod config;
pub mod incremental;
pub mod metrics;
pub mod diagnostics;
pub mod discovery;
pub mod ledger;
pub mod lock;
pub mod session;
pub mod server;
pub mod state_cache;
pub mod subscriptions;
pub mod time;
pub mod transport;
pub mod worker_process;

pub use config::{ConfigOverrides, Endpoint, HostConfig, DEFAULT_QUEUE_CAPACITY};
pub use server::{run, RunError, Service, ServiceInner};
