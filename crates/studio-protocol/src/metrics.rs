//! M2 性能与稳定性快照：任务耗时、队列深度、帧统计、内存 / 进程指标与恢复统计。
//!
//! 这些类型同时被 `metrics` 协议方法、CLI `studio metrics`、MCP 与观察者复用。

use serde::{Deserialize, Serialize};

/// `metrics` 方法参数。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricsParams {
    /// 是否包含逐任务耗时明细（默认包含）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_tasks: Option<bool>,
    /// 返回的耗时明细上限（默认 100，最大 1000）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_limit: Option<usize>,
}

/// 队列 / 有界并发指标。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueueMetrics {
    pub capacity: usize,
    pub depth: usize,
    pub peak_depth: usize,
    pub accepted: u64,
    pub rejected_full: u64,
}

/// 单个任务的耗时明细。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskTiming {
    pub task_id: String,
    pub request_id: Option<String>,
    pub method: Option<String>,
    pub status: String,
    pub duration_ms: f64,
    pub finished_at: String,
}

/// 任务统计。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TaskMetrics {
    pub submitted: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub active: u64,
    pub timings: Vec<TaskTiming>,
}

/// 抓帧 / 帧统计。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrameMetrics {
    pub requested: u64,
    pub succeeded: u64,
    pub failed: u64,
    pub dropped_slow_consumers: u64,
    pub total_bytes: u64,
    pub last_latency_ms: Option<f64>,
    pub avg_latency_ms: f64,
    pub max_latency_ms: f64,
    pub last_png_path: Option<String>,
    pub last_captured_at: Option<String>,
}

/// host 自身与子进程资源指标。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProcessMetrics {
    pub pid: u32,
    pub rss_bytes: u64,
    pub virtual_bytes: u64,
    pub threads: u64,
    pub session_count: usize,
    pub worker_count: usize,
    pub worker_pids: Vec<u32>,
    pub subscription_count: usize,
}

/// 缓存复用 / 增量计算指标。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheMetrics {
    pub digest_hits: u64,
    pub digest_misses: u64,
    pub digest_invalidations: u64,
    pub session_reuses: u64,
    pub open_requests: u64,
    pub worker_spawns: u64,
    pub worker_restarts: u64,
    pub worker_reuse: u64,
}

/// 订阅推送统计（慢消费者语义）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SubscriptionMetrics {
    pub active: usize,
    pub delivered: u64,
    pub dropped_slow: u64,
    pub dropped_by_topic: u64,
}

/// 检查点 / 崩溃恢复指标。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RecoveryMetrics {
    pub checkpoints_loaded: usize,
    pub recovered_sessions: usize,
    pub recovered_tasks: usize,
    pub resumed_generations: u64,
    pub last_checkpoint_at: Option<String>,
}

/// 一次 `metrics` 查询的完整快照。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub collected_at: String,
    pub uptime_ms: f64,
    pub queue: QueueMetrics,
    pub tasks: TaskMetrics,
    pub frames: FrameMetrics,
    pub process: ProcessMetrics,
    pub cache: CacheMetrics,
    pub subscriptions: SubscriptionMetrics,
    pub recovery: RecoveryMetrics,
}
