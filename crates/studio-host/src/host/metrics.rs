//! M2 指标收集：队列、任务耗时、帧统计、进程资源与缓存复用，并落盘到运行根目录。
//!
//! `ServiceInner::metrics()` 汇总台账、订阅、会话与检查点统计；每次查询都会把
//! 最新快照原子写入 `<run_root>/metrics/latest.json`，同时在响应里返回同一份数据。

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;
use studio_platform::current_process_metrics;
use studio_protocol::{
    CacheMetrics, ErrorBody, FrameMetrics, MetricsParams, MetricsSnapshot, ProcessMetrics,
    QueueMetrics, RecoveryMetrics, SubscriptionMetrics, TaskMetrics,
};

use super::state::ServiceInner;
use super::time::now_rfc3339;

#[derive(Debug, Default)]
struct FrameState {
    requested: u64,
    succeeded: u64,
    failed: u64,
    total_bytes: u64,
    total_latency_ms: f64,
    last_latency_ms: Option<f64>,
    max_latency_ms: f64,
    last_png_path: Option<String>,
    last_captured_at: Option<String>,
}

/// 线程安全指标收集器。
pub struct MetricsCollector {
    started: Instant,
    frames: Mutex<FrameState>,
    queue_accepted: AtomicU64,
    queue_rejected_full: AtomicU64,
    digest_hits: AtomicU64,
    digest_misses: AtomicU64,
    digest_invalidations: AtomicU64,
    session_reuses: AtomicU64,
    open_requests: AtomicU64,
    worker_spawns: AtomicU64,
    worker_restarts: AtomicU64,
    worker_reuse: AtomicU64,
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::new()
    }
}

impl MetricsCollector {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            frames: Mutex::new(FrameState::default()),
            queue_accepted: AtomicU64::new(0),
            queue_rejected_full: AtomicU64::new(0),
            digest_hits: AtomicU64::new(0),
            digest_misses: AtomicU64::new(0),
            digest_invalidations: AtomicU64::new(0),
            session_reuses: AtomicU64::new(0),
            open_requests: AtomicU64::new(0),
            worker_spawns: AtomicU64::new(0),
            worker_restarts: AtomicU64::new(0),
            worker_reuse: AtomicU64::new(0),
        }
    }

    pub fn uptime_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
    pub fn queue_accepted(&self) {
        self.queue_accepted.fetch_add(1, Ordering::Relaxed);
    }
    pub fn queue_rejected_full(&self) {
        self.queue_rejected_full.fetch_add(1, Ordering::Relaxed);
    }
    pub fn digest_hit(&self) {
        self.digest_hits.fetch_add(1, Ordering::Relaxed);
    }
    pub fn digest_miss(&self) {
        self.digest_misses.fetch_add(1, Ordering::Relaxed);
    }
    pub fn digest_invalidation(&self) {
        self.digest_invalidations.fetch_add(1, Ordering::Relaxed);
    }
    pub fn session_reuse(&self) {
        self.session_reuses.fetch_add(1, Ordering::Relaxed);
    }
    pub fn open_request(&self) {
        self.open_requests.fetch_add(1, Ordering::Relaxed);
    }
    pub fn worker_spawn(&self) {
        self.worker_spawns.fetch_add(1, Ordering::Relaxed);
    }
    pub fn worker_restart(&self) {
        self.worker_restarts.fetch_add(1, Ordering::Relaxed);
        self.worker_spawn();
    }
    pub fn worker_reuse(&self) {
        self.worker_reuse.fetch_add(1, Ordering::Relaxed);
    }

    pub fn capture_requested(&self) {
        self.frames.lock().requested += 1;
    }

    pub fn capture_succeeded(&self, elapsed: Duration, bytes: u64, png_path: &str) {
        let mut f = self.frames.lock();
        let ms = elapsed.as_secs_f64() * 1000.0;
        f.succeeded += 1;
        f.total_bytes = f.total_bytes.saturating_add(bytes);
        f.total_latency_ms += ms;
        f.last_latency_ms = Some(ms);
        f.max_latency_ms = f.max_latency_ms.max(ms);
        f.last_png_path = Some(png_path.to_string());
        f.last_captured_at = Some(now_rfc3339());
    }

    pub fn capture_failed(&self) {
        self.frames.lock().failed += 1;
    }

    /// 把最新快照写入 `<run_root>/metrics/latest.json`（临时文件 + rename 原子替换）。
    pub fn persist(run_root: &Path, snapshot: &MetricsSnapshot) -> std::io::Result<String> {
        let dir = run_root.join("metrics");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("latest.json");
        let tmp = dir.join(format!("latest.{}.tmp", std::process::id()));
        let data = serde_json::to_vec(snapshot)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, &path)?;
        Ok(path.display().to_string())
    }

    pub fn frame_metrics(&self, dropped_slow: u64) -> FrameMetrics {
        let f = self.frames.lock();
        let avg = if f.succeeded == 0 {
            0.0
        } else {
            f.total_latency_ms / f.succeeded as f64
        };
        FrameMetrics {
            requested: f.requested,
            succeeded: f.succeeded,
            failed: f.failed,
            dropped_slow_consumers: dropped_slow,
            total_bytes: f.total_bytes,
            last_latency_ms: f.last_latency_ms,
            avg_latency_ms: avg,
            max_latency_ms: f.max_latency_ms,
            last_png_path: f.last_png_path.clone(),
            last_captured_at: f.last_captured_at.clone(),
        }
    }

    pub fn queue_metrics(&self, capacity: usize, depth: usize, peak_depth: usize) -> QueueMetrics {
        QueueMetrics {
            capacity,
            depth,
            peak_depth,
            accepted: self.queue_accepted.load(Ordering::Relaxed),
            rejected_full: self.queue_rejected_full.load(Ordering::Relaxed),
        }
    }

    pub fn cache_metrics(&self) -> CacheMetrics {
        CacheMetrics {
            digest_hits: self.digest_hits.load(Ordering::Relaxed),
            digest_misses: self.digest_misses.load(Ordering::Relaxed),
            digest_invalidations: self.digest_invalidations.load(Ordering::Relaxed),
            session_reuses: self.session_reuses.load(Ordering::Relaxed),
            open_requests: self.open_requests.load(Ordering::Relaxed),
            worker_spawns: self.worker_spawns.load(Ordering::Relaxed),
            worker_restarts: self.worker_restarts.load(Ordering::Relaxed),
            worker_reuse: self.worker_reuse.load(Ordering::Relaxed),
        }
    }

    pub fn build_snapshot(
        &self,
        queue: QueueMetrics,
        tasks: TaskMetrics,
        process: ProcessMetrics,
        subscriptions: SubscriptionMetrics,
        recovery: RecoveryMetrics,
    ) -> MetricsSnapshot {
        let frame_drops = subscriptions.dropped_slow;
        MetricsSnapshot {
            collected_at: now_rfc3339(),
            uptime_ms: self.uptime_ms(),
            queue,
            tasks,
            frames: self.frame_metrics(frame_drops),
            process,
            cache: self.cache_metrics(),
            subscriptions,
            recovery,
        }
    }
}

/// 供检查点 / 指标落盘复用的原子 JSON 写入。
pub fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let bytes =
        serde_json::to_vec(value).map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// 进程指标占位工厂，供 service 填充会话 / worker 信息使用。
///
/// 真实取值（RSS / 虚拟内存 / 线程数）由 `studio-platform` 按平台采集；
/// 非 Linux 平台走 Win32 API 或明确回退（来源记录在平台层 `source`）。
pub fn process_metrics(sessions: usize, workers: Vec<u32>, subscriptions: usize) -> ProcessMetrics {
    let m = current_process_metrics();
    ProcessMetrics {
        pid: m.pid,
        rss_bytes: m.rss_bytes,
        virtual_bytes: m.virtual_bytes,
        threads: m.threads,
        session_count: sessions,
        worker_count: workers.len(),
        worker_pids: workers,
        subscription_count: subscriptions,
    }
}

impl ServiceInner {
    /// M2：汇总并落盘性能 / 稳定性指标。
    pub(crate) async fn collect_metrics(
        &self,
        params: MetricsParams,
    ) -> Result<MetricsSnapshot, ErrorBody> {
        let include_tasks = params.include_tasks.unwrap_or(true);
        let limit = params.history_limit.unwrap_or(100).min(1000);
        let (queue, tasks) = {
            let ledger = self.ledger.lock();
            let depth = ledger.active_count();
            let queue =
                self.perf
                    .queue_metrics(self.config.queue_capacity, depth, ledger.peak_depth());
            let tasks = ledger.task_metrics(include_tasks, limit);
            (queue, tasks)
        };
        let (active_subs, delivered, dropped_slow, dropped_by_topic) = self.subs.stats();
        let subscriptions = SubscriptionMetrics {
            active: active_subs,
            delivered,
            dropped_slow,
            dropped_by_topic,
        };
        let map = self.sessions.read().await;
        let mut worker_pids = Vec::new();
        for session in map.values() {
            if let Some(worker) = session.worker.lock().as_ref() {
                worker_pids.push(worker.pid());
            }
        }
        let process = process_metrics(map.len(), worker_pids, active_subs);
        drop(map);
        let recovered_sessions = {
            let recovery = self.recovery.lock();
            recovery.values().filter(|cp| !cp.stopped).count()
        };
        // 锁顺序：recovery 释放后再取 last_checkpoint_at，避免与 persist_checkpoint 相反顺序死锁。
        let last_checkpoint_at = self.last_checkpoint_at.lock().clone();
        let recovery = RecoveryMetrics {
            checkpoints_loaded: self.checkpoints_loaded,
            recovered_sessions,
            recovered_tasks: self.recovered_tasks,
            resumed_generations: self
                .resumed_generations
                .load(std::sync::atomic::Ordering::Relaxed),
            last_checkpoint_at,
        };
        let snapshot = self
            .perf
            .build_snapshot(queue, tasks, process, subscriptions, recovery);
        // 落盘失败不应让指标查询失败；错误写入诊断流便于排查。
        if let Err(err) = MetricsCollector::persist(&self.config.run_root, &snapshot) {
            eprintln!("metrics persist failed: {err}");
        }
        Ok(snapshot)
    }
}
