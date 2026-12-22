//! 物理实例配置与单步输入。

use crate::ffi::FitCapsule;

/// `fit_step` 的 10 通道输入：`{vx,vy,vz, ax,ay,az, 1,1,1,1}`。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepInput {
    /// 根平移速度（当前局部系，米/秒）。
    pub velocity: [f32; 3],
    /// 根加速度（米/秒²）。
    pub acceleration: [f32; 3],
    /// 通道掩码（上游默认 1,1,1,1）。
    pub channels: [f32; 4],
}

impl Default for StepInput {
    fn default() -> Self {
        Self {
            velocity: [0.0; 3],
            acceleration: [0.0; 3],
            channels: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl StepInput {
    /// 展开为上游要求的 `[f32; 10]` 布局。
    pub fn into_raw(self) -> [f32; 10] {
        [
            self.velocity[0],
            self.velocity[1],
            self.velocity[2],
            self.acceleration[0],
            self.acceleration[1],
            self.acceleration[2],
            self.channels[0],
            self.channels[1],
            self.channels[2],
            self.channels[3],
        ]
    }
}

/// 物理实例配置。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsConfig {
    /// 物理帧率（Hz），上游默认 60。
    pub steps_per_second: f32,
    /// 每步子步数。
    pub substeps: i32,
    /// 覆盖 DRF3 约束次数；0 表示使用轮廓默认值。
    pub override_passes: i32,
    /// 可选逐片 CPU sleep：0 关闭（默认），2..=36000 为稳定 tick 数。
    /// 对应上游 `fit_local_sleep(handle, quiet_steps)`。
    pub sleep_quiet_steps: i32,
    /// 平移惯性初值（上游默认 0.45）。
    pub inertia_translation: f32,
    /// 旋转惯性初值（上游默认 0.40）。
    pub inertia_rotation: f32,
    /// 初始根速度（局部系，米/秒）。
    pub root_velocity: [f32; 3],
}

impl Default for PhysicsConfig {
    fn default() -> Self {
        Self {
            steps_per_second: 60.0,
            substeps: 4,
            override_passes: 0,
            sleep_quiet_steps: 0,
            inertia_translation: 0.45,
            inertia_rotation: 0.40,
            root_velocity: [0.0; 3],
        }
    }
}

/// 一步提交的完整输入。
#[derive(Clone, Debug, Default)]
pub struct StepCommand {
    pub input: StepInput,
    /// 移动胶囊碰撞体（至多 64 个；顺序保持稳定）。
    pub capsules: Vec<FitCapsule>,
}

/// 上游 `fit_stats` 数组的有意义下标（见 Flow.cpp 统计写入位置）。
pub mod stats_index {
    pub const PRESSURE_AVG_X: usize = 0;
    pub const PRESSURE_AVG_Y: usize = 1;
    pub const PRESSURE_MAX: usize = 2;
    pub const VOLUME_FLUX: usize = 3;
    pub const APERTURE: usize = 5;
    pub const CONTACT_EVENTS: usize = 6;
    pub const CONTACT_DEPTH: usize = 7;
    pub const REACH_CONFLICTS: usize = 8;
    pub const SELF_EVENTS: usize = 9;
    pub const SELF_DEPTH: usize = 10;
    pub const MAX_SPEED: usize = 11;
    pub const CONTACTS_USED: usize = 19;
    pub const SUBSTEPS: usize = 20;
}
