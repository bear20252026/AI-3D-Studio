//! 服务内部状态定义。
//!
//! 字段按模块划分访问：台账 / 资源确认记录 / 摘要缓存 / 恢复检查点 / 最近检查点
//! 时间用 [`parking_lot::Mutex`]（非中毒锁，持锁路径不跨 await）；会话表是
//! 异步读写锁；订阅注册表与指标收集器为 `Arc` 共享。

use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::RwLock;

use studio_protocol::SessionId;

use super::checkpoint::SessionCheckpoint;
use super::config::HostConfig;
use super::incremental::DigestCache;
use super::ledger::Ledger;
use super::metrics::MetricsCollector;
use super::session::Session;
use super::subscriptions::Subscriptions;
use crate::assets::ConsentStore;

/// 服务内部状态（由 `Arc` 包裹，跨任务共享）。
pub struct ServiceInner {
    pub(crate) config: HostConfig,
    pub(crate) ledger: Mutex<Ledger>,
    pub(crate) sessions: RwLock<HashMap<SessionId, Arc<Session>>>,
    pub(crate) subs: Arc<Subscriptions>,
    pub(crate) asset_store: Mutex<ConsentStore>,
    pub(crate) task_seq: AtomicU64,
    pub(crate) sub_seq: AtomicU64,
    pub(crate) perf: Arc<MetricsCollector>,
    pub(crate) digest_cache: Mutex<DigestCache>,
    pub(crate) recovery: Mutex<HashMap<String, SessionCheckpoint>>,
    pub(crate) checkpoints_loaded: usize,
    pub(crate) recovered_tasks: usize,
    pub(crate) resumed_generations: AtomicU64,
    pub(crate) last_checkpoint_at: Mutex<Option<String>>,
}

/// 服务句柄。
pub type Service = Arc<ServiceInner>;
