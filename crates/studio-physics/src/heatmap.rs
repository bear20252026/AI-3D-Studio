//! 碰撞/运动热力图输出。
//!
//! Phase 3 热力图由顶点运动幅值（`motion` 视图）归一化得到；接触事件/深度等
//! 标量汇总来自上游 `fit_stats`。这里不伪造逐顶点穿透深度：上游未在该 ABI
//! 暴露逐顶点接触深度时，只给出速度幅值热力图与层级标量。

use crate::config::stats_index;
use crate::error::PhysicsError;
use crate::ring::{LayerFrame, VertexFrame};

/// 单个顶点的热力单元。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeatmapCell {
    pub layer: i32,
    pub index: usize,
    /// 运动幅值（米/秒，按上游 motion 视图语义）。
    pub speed: f32,
    /// 归一化热度 0..=1。
    pub normalized: f32,
}

/// 单层热力图。
#[derive(Clone, Debug, PartialEq)]
pub struct LayerHeatmap {
    pub layer: i32,
    pub count: usize,
    pub max_speed: f32,
    pub cells: Vec<HeatmapCell>,
}

/// 整帧热力图汇总。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeatmapReport {
    pub layers: Vec<LayerHeatmap>,
    /// 全帧最大运动幅值。
    pub max_speed: f32,
    /// 上游接触事件计数（无原生统计时为 0）。
    pub contact_events: u32,
    /// 上游报告的最大接触深度（米）。
    pub contact_depth: f32,
    /// 自碰撞事件计数。
    pub self_events: u32,
    /// 自碰撞最大深度（米）。
    pub self_depth: f32,
}

impl HeatmapReport {
    /// 从一帧顶点数据生成速度热力图。`reference_speed` 为归一化参考速度（米/秒），
    /// 实际归一化取帧内最大速度与参考速度的较大值，避免静止帧除零。
    pub fn from_frame(frame: &VertexFrame, reference_speed: f32) -> Result<Self, PhysicsError> {
        frame.validate()?;
        let mut layers = Vec::with_capacity(frame.layers.len());
        let mut max_speed = 0.0f32;
        let mut contact_events = 0u32;
        let mut contact_depth = 0.0f32;
        let mut self_events = 0u32;
        let mut self_depth = 0.0f32;

        for layer in &frame.layers {
            let speeds: Vec<f32> = layer.motion.iter().map(|p| p.magnitude()).collect();
            let layer_max = speeds.iter().copied().fold(0.0f32, f32::max);
            max_speed = max_speed.max(layer_max);

            let denom = layer_max.max(reference_speed.max(1e-6));
            let cells = speeds
                .iter()
                .enumerate()
                .map(|(index, &speed)| HeatmapCell {
                    layer: layer.layer,
                    index,
                    speed,
                    normalized: (speed / denom).clamp(0.0, 1.0),
                })
                .collect();

            contact_events += Self::stat(layer, stats_index::CONTACT_EVENTS) as u32;
            contact_depth = contact_depth.max(Self::stat(layer, stats_index::CONTACT_DEPTH));
            self_events += Self::stat(layer, stats_index::SELF_EVENTS) as u32;
            self_depth = self_depth.max(Self::stat(layer, stats_index::SELF_DEPTH));

            layers.push(LayerHeatmap {
                layer: layer.layer,
                count: layer.count,
                max_speed: layer_max,
                cells,
            });
        }

        Ok(Self {
            layers,
            max_speed,
            contact_events,
            contact_depth,
            self_events,
            self_depth,
        })
    }

    /// 读取上游 `fit_stats` 下标；缺失或越界返回 0，不伪造事件计数。
    fn stat(layer: &LayerFrame, idx: usize) -> f32 {
        layer.stats.get(idx).copied().unwrap_or(0.0)
    }

    /// 并入上游层级接触/自碰撞标量（来自 `fit_stats`）。
    pub fn with_stats(
        mut self,
        contact_events: u32,
        contact_depth: f32,
        self_events: u32,
        self_depth: f32,
    ) -> Self {
        self.contact_events = contact_events;
        self.contact_depth = contact_depth;
        self.self_events = self_events;
        self.self_depth = self_depth;
        self
    }
}
