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
//! | [`state`] | 服务内部状态定义（锁字段与共享句柄） |
//! | [`rpc`] | 请求分发与各方法 RPC 实现 |
//! | [`lifecycle`] | 会话 / 服务生命周期：构造、打开、拆除、检查点、恢复 |
//! | [`events`] | worker 事件循环：状态缓存、订阅推送、台账回填 |
//! | [`bootstrap`] | 启动 / 监听 / 退出清理主流程与连接处理器 |
//! | [`time`] | UTC RFC3339 时间戳辅助 |

pub mod bootstrap;
pub mod checkpoint;
pub mod config;
pub mod events;
pub mod incremental;
pub mod metrics;
pub mod diagnostics;
pub mod discovery;
pub mod ledger;
pub mod lifecycle;
pub mod lock;
pub mod rpc;
pub mod session;
pub mod state;
pub mod state_cache;
pub mod subscriptions;
pub mod time;
pub mod transport;
pub mod worker_process;

pub use bootstrap::{run, RunError};
pub use config::{ConfigOverrides, Endpoint, HostConfig, DEFAULT_QUEUE_CAPACITY};
pub use state::{Service, ServiceInner};
