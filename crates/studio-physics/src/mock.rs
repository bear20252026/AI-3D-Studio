//! 离线模拟求解器：无原生库时用于调度/交接/热力图逻辑测试，不冒充 ThreadFit。

use crate::config::StepCommand;
use crate::error::PhysicsError;
use crate::ffi::{FitPlane, FitPoint, FitWind};
use crate::native::Solver;
use crate::ring::LayerFrame;
use std::sync::atomic::{AtomicU64, Ordering};

/// 确定性模拟实例：静止网格 + 零运动；可配置各层 sleep 状态与步骤失败。
pub struct MockSolver {
    parts: usize,
    count: usize,
    sleep_flags: Vec<Option<bool>>,
    steps: AtomicU64,
    pub fail_step: bool,
}

impl MockSolver {
    pub fn new(parts: usize, count: usize, sleep_flags: Vec<Option<bool>>) -> Self {
        Self {
            parts,
            count,
            sleep_flags,
            steps: AtomicU64::new(0),
            fail_step: false,
        }
    }

    #[allow(dead_code)]
    pub fn steps(&self) -> u64 {
        self.steps.load(Ordering::Relaxed)
    }
}

impl Solver for MockSolver {
    fn parts(&self) -> usize {
        self.parts
    }

    fn step(&mut self, _cmd: &StepCommand, _winds: &[FitWind]) -> Result<(), PhysicsError> {
        if self.fail_step {
            return Err(PhysicsError::InvalidArgument("模拟步骤失败".to_string()));
        }
        self.steps.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn set_pose(
        &mut self,
        _layer: i32,
        _points: Vec<FitPoint>,
        _planes: Vec<FitPlane>,
    ) -> Result<(), PhysicsError> {
        Ok(())
    }

    fn set_local_sleep(&mut self, _quiet: i32) -> Result<(), PhysicsError> {
        Ok(())
    }

    fn sleeping(&self, layer: i32) -> Result<Option<bool>, PhysicsError> {
        Ok(self.sleep_flags.get(layer as usize).copied().flatten())
    }

    fn reset(&mut self) -> Result<(), PhysicsError> {
        Ok(())
    }

    fn discontinuity(&mut self) -> Result<(), PhysicsError> {
        Ok(())
    }

    fn read_frame(&self) -> Result<Vec<LayerFrame>, PhysicsError> {
        let mut out = Vec::with_capacity(self.parts);
        for layer in 0..self.parts as i32 {
            let xyz = (0..self.count)
                .map(|i| FitPoint::new(i as f32 * 0.01, layer as f32 * 0.05, 0.0))
                .collect();
            // 模拟一个很小的运动幅值，便于热力图归一化测试。
            let motion = (0..self.count)
                .map(|i| FitPoint::new(0.0, (i as f32) * 0.001, 0.0))
                .collect();
            out.push(LayerFrame {
                layer,
                count: self.count,
                xyz,
                motion,
                stats: Vec::new(),
            });
        }
        Ok(out)
    }
}
