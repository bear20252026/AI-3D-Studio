//! 逐帧求解诊断与长稳累加统计。
//!
//! 收集真实 ThreadFit FFI（或离线模拟兜底）每帧的有限值、峰值速度、运动视图
//! 能量、位置边界、帧间位移与上游接触/自碰撞标量，用于 soak 报告中的
//! FPS / 零 NaN / 能量 / 稳定性数据。
//!
//! 说明：能量按单位质量的运动视图幅值平方和估算（`0.5·Σ|v|²`），上游 motion
//! 视图语义为“运动/速度视图”，该指标用于长稳趋势观察，不代表严格物理动能。

use crate::config::stats_index;
use crate::ring::{LayerFrame, VertexFrame};
use std::time::Duration;

/// 单帧诊断采样。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameSample {
    /// 帧序号（单调递增）。
    pub seq: u64,
    /// 顶点总数。
    pub vertices: usize,
    /// 非有限值（NaN/Inf）计数；有限值帧应为 0。
    pub non_finite: usize,
    /// 帧内位置幅值上界（米）。
    pub max_position: f32,
    /// 帧内运动视图幅值上界（米/秒语义）。
    pub max_speed: f32,
    /// 运动视图能量（单位质量，`0.5·Σ|v|²`）。
    pub kinetic_energy: f32,
    /// 与上一帧匹配顶点的最大位移（米）；首帧为 0。
    pub max_delta: f32,
    /// 接触事件计数（上游 `fit_stats[6]`）。
    pub contact_events: u32,
    /// 最大接触深度（米，`fit_stats[7]`）。
    pub contact_depth: f32,
    /// 自碰撞事件计数（`fit_stats[9]`）。
    pub self_events: u32,
    /// 自碰撞最大深度（米，`fit_stats[10]`）。
    pub self_depth: f32,
}

fn stat(layer: &LayerFrame, idx: usize) -> f32 {
    layer.stats.get(idx).copied().unwrap_or(0.0)
}

fn non_finite_count(frame: &VertexFrame) -> usize {
    let mut n = 0usize;
    for layer in &frame.layers {
        for p in &layer.xyz {
            if !p.finite() {
                n += 1;
            }
        }
        for p in &layer.motion {
            if !p.finite() {
                n += 1;
            }
        }
        for s in &layer.stats {
            if !s.is_finite() {
                n += 1;
            }
        }
    }
    n
}

/// 长稳累加器：跨帧聚合峰值/均值/边界。
#[derive(Clone, Debug)]
pub struct RunAccumulator {
    frames: u64,
    finite_frames: u64,
    non_finite_total: u64,
    vertices: usize,
    max_speed: f32,
    energy_sum: f64,
    energy_peak: f32,
    max_position: f32,
    max_delta: f32,
    contact_events: u32,
    contact_depth: f32,
    self_events: u32,
    self_depth: f32,
    prev: Option<VertexFrame>,
}

impl Default for RunAccumulator {
    fn default() -> Self {
        Self::new()
    }
}

impl RunAccumulator {
    pub fn new() -> Self {
        Self {
            frames: 0,
            finite_frames: 0,
            non_finite_total: 0,
            vertices: 0,
            max_speed: 0.0,
            energy_sum: 0.0,
            energy_peak: 0.0,
            max_position: 0.0,
            max_delta: 0.0,
            contact_events: 0,
            contact_depth: 0.0,
            self_events: 0,
            self_depth: 0.0,
            prev: None,
        }
    }

    /// 观察一帧并返回该帧采样；更新跨帧聚合。
    pub fn observe(&mut self, frame: &VertexFrame) -> FrameSample {
        let non_finite = non_finite_count(frame);
        let mut vertices = 0usize;
        let mut max_position = 0.0f32;
        let mut max_speed = 0.0f32;
        let mut energy = 0.0f32;
        let mut contact_events = 0u32;
        let mut contact_depth = 0.0f32;
        let mut self_events = 0u32;
        let mut self_depth = 0.0f32;

        for layer in &frame.layers {
            vertices += layer.count;
            for p in &layer.xyz {
                max_position = max_position.max(p.magnitude());
            }
            for p in &layer.motion {
                let s = p.magnitude();
                max_speed = max_speed.max(s);
                energy += s * s;
            }
            contact_events += stat(layer, stats_index::CONTACT_EVENTS) as u32;
            contact_depth = contact_depth.max(stat(layer, stats_index::CONTACT_DEPTH));
            self_events += stat(layer, stats_index::SELF_EVENTS) as u32;
            self_depth = self_depth.max(stat(layer, stats_index::SELF_DEPTH));
        }
        energy *= 0.5;

        let max_delta = match &self.prev {
            Some(prev) => max_frame_delta(prev, frame),
            None => 0.0,
        };

        let sample = FrameSample {
            seq: frame.seq,
            vertices,
            non_finite,
            max_position,
            max_speed,
            kinetic_energy: energy,
            max_delta,
            contact_events,
            contact_depth,
            self_events,
            self_depth,
        };

        self.frames += 1;
        self.vertices = vertices;
        if non_finite == 0 {
            self.finite_frames += 1;
        } else {
            self.non_finite_total += non_finite as u64;
        }
        self.max_speed = self.max_speed.max(max_speed);
        self.energy_sum += energy as f64;
        self.energy_peak = self.energy_peak.max(energy);
        self.max_position = self.max_position.max(max_position);
        self.max_delta = self.max_delta.max(max_delta);
        self.contact_events += contact_events;
        self.contact_depth = self.contact_depth.max(contact_depth);
        self.self_events += self_events;
        self.self_depth = self.self_depth.max(self_depth);
        self.prev = Some(frame.clone());

        sample
    }

    /// 已发布帧数。
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// 有限值帧数（NaN/Inf 计数为 0）。
    pub fn finite_frames(&self) -> u64 {
        self.finite_frames
    }

    /// 累计非有限值计数。
    pub fn non_finite_total(&self) -> u64 {
        self.non_finite_total
    }

    /// 每帧平均运动视图能量。
    pub fn energy_mean(&self) -> f64 {
        if self.frames == 0 {
            0.0
        } else {
            self.energy_sum / self.frames as f64
        }
    }

    /// 能量峰值。
    pub fn energy_peak(&self) -> f32 {
        self.energy_peak
    }

    /// 帧内位置幅值上界。
    pub fn max_position(&self) -> f32 {
        self.max_position
    }

    /// 帧间位移上界（稳定性指标）。
    pub fn max_delta(&self) -> f32 {
        self.max_delta
    }

    /// 峰值运动视图速度。
    pub fn max_speed(&self) -> f32 {
        self.max_speed
    }

    /// 接触事件累计。
    pub fn contact_events(&self) -> u32 {
        self.contact_events
    }

    /// 自碰撞事件累计。
    pub fn self_events(&self) -> u32 {
        self.self_events
    }

    /// 最大接触深度。
    pub fn contact_depth(&self) -> f32 {
        self.contact_depth
    }

    /// 最大自碰撞深度。
    pub fn self_depth(&self) -> f32 {
        self.self_depth
    }

    /// 顶点数（最近一帧）。
    pub fn vertices(&self) -> usize {
        self.vertices
    }

    /// 平均求解帧率（帧/秒）。
    pub fn fps(&self, elapsed: Duration) -> f64 {
        if elapsed.as_secs_f64() > 0.0 {
            self.frames as f64 / elapsed.as_secs_f64()
        } else {
            0.0
        }
    }
}

/// 计算两帧按层、按下标匹配的最大位移；层计数不一致则该层跳过。
fn max_frame_delta(prev: &VertexFrame, now: &VertexFrame) -> f32 {
    let mut out = 0.0f32;
    for (a, b) in prev.layers.iter().zip(now.layers.iter()) {
        if a.count != b.count {
            continue;
        }
        for (pa, pb) in a.xyz.iter().zip(b.xyz.iter()) {
            let dx = pa.x - pb.x;
            let dy = pa.y - pb.y;
            let dz = pa.z - pb.z;
            out = out.max((dx * dx + dy * dy + dz * dz).sqrt());
        }
    }
    out
}
