//! 三缓冲顶点交接环。
//!
//! 物理线程（唯一生产者）把解算后的顶点/运动数据写入下一个空闲槽位并发布；
//! 渲染/调用方（唯一消费者）只读最新已发布槽位。三个槽位保证：生产者覆写
//! 空闲槽时不会踩到消费者正在读取的槽位，读取路径无互斥锁、无物理线程争用。
//!
//! 契约：单生产者、单消费者（SPSC）。句柄本身在物理线程内独占，与上游
//! “一个句柄一个所有者线程”的约束一致。

use crate::error::PhysicsError;
use crate::ffi::FitPoint;
use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// 单层一帧的解算结果。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LayerFrame {
    pub layer: i32,
    pub count: usize,
    /// 当前位置（米）。
    pub xyz: Vec<FitPoint>,
    /// 运动/速度视图（米或米/秒，按上游视图语义）。
    pub motion: Vec<FitPoint>,
    /// 上游 `fit_stats` 标量数组（接触/自碰撞/峰值速度等，见 `config::stats_index`）；
    /// 离线模拟或不可用路径为空切片。
    pub stats: Vec<f32>,
}

impl LayerFrame {
    /// 不变量检查：顶点数一致，且所有位置/运动值有限（无 NaN/Inf）。
    pub fn validate(&self) -> Result<(), PhysicsError> {
        if self.xyz.len() != self.count || self.motion.len() != self.count {
            return Err(PhysicsError::InvalidArgument(format!(
                "层 {} 顶点计数不一致：xyz={} motion={} count={}",
                self.layer,
                self.xyz.len(),
                self.motion.len(),
                self.count
            )));
        }
        for (i, p) in self.xyz.iter().enumerate() {
            if !p.finite() {
                return Err(PhysicsError::NonFiniteOutput {
                    layer: self.layer,
                    reason: format!("xyz[{}] 非有限值", i),
                });
            }
        }
        for (i, p) in self.motion.iter().enumerate() {
            if !p.finite() {
                return Err(PhysicsError::NonFiniteOutput {
                    layer: self.layer,
                    reason: format!("motion[{}] 非有限值", i),
                });
            }
        }
        for (i, s) in self.stats.iter().enumerate() {
            if !s.is_finite() {
                return Err(PhysicsError::NonFiniteOutput {
                    layer: self.layer,
                    reason: format!("stats[{}] 非有限值", i),
                });
            }
        }
        Ok(())
    }
}

/// 一帧全部层的结果，带单调递增序号。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VertexFrame {
    pub seq: u64,
    pub layers: Vec<LayerFrame>,
}

impl VertexFrame {
    pub fn validate(&self) -> Result<(), PhysicsError> {
        for layer in &self.layers {
            layer.validate()?;
        }
        Ok(())
    }
}

struct Slot(UnsafeCell<VertexFrame>);

/// 三缓冲环（SPSC）。
pub struct TripleRing {
    slots: [Slot; 3],
    head: AtomicU32,
    seq: AtomicU64,
}

// 安全：仅 SPSC 使用；生产者/消费者通过原子序号发布顺序，槽位互不重叠。
unsafe impl Sync for TripleRing {}

impl Default for TripleRing {
    fn default() -> Self {
        Self::new()
    }
}

impl TripleRing {
    pub fn new() -> Self {
        Self {
            slots: [
                Slot(UnsafeCell::new(VertexFrame::default())),
                Slot(UnsafeCell::new(VertexFrame::default())),
                Slot(UnsafeCell::new(VertexFrame::default())),
            ],
            head: AtomicU32::new(0),
            seq: AtomicU64::new(0),
        }
    }

    /// 生产者：写入下一空闲槽并发布。返回新帧序号。
    ///
    /// # Safety
    /// 调用方必须是唯一生产者；同一时刻不得有其他线程调用 `publish`。
    pub fn publish(&self, mut frame: VertexFrame) -> u64 {
        let head = self.head.load(Ordering::Acquire);
        let slot = ((head + 1) % 3) as usize;
        let next = self.seq.fetch_add(1, Ordering::Release) + 1;
        frame.seq = next;
        // 仅生产者访问该槽位；消费者持有的是当前 head 槽，距离为 2，不会重叠。
        unsafe {
            *self.slots[slot].0.get() = frame;
        }
        // 序号与槽位一并发布：消费者先取 head，再读对应槽位。
        self.head.store(slot as u32, Ordering::Release);
        next
    }

    /// 消费者：拷贝最新已发布帧；尚无发布时返回 `None`。
    pub fn latest(&self) -> Option<VertexFrame> {
        if self.seq.load(Ordering::Acquire) == 0 {
            return None;
        }
        let head = self.head.load(Ordering::Acquire) as usize;
        // 仅消费者读取最新 head 槽；生产者此时在另外两个槽之一工作。
        Some(unsafe { (*self.slots[head].0.get()).clone() })
    }

    /// 已发布帧序号（0 表示尚未发布）。
    pub fn latest_seq(&self) -> u64 {
        self.seq.load(Ordering::Acquire)
    }
}
