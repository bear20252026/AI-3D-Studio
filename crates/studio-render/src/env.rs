//! 程序化环境 / IBL 预设：三点方向光 + 环境辐照度近似。
//!
//! Phase 2 不加载外部 HDRI 文件；内置影棚与渐变天空两套程序化预设，
//! 方向光与环境色在 CPU 侧解析后上传到 shader uniform。

use crate::math::Vec3;
use crate::types::EnvironmentPreset;

/// 一次渲染使用的环境光照参数（方向均为归一化指向方向）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvironmentLighting {
    /// 环境辐照度倍率（IBL 近似）。
    pub ambient: f32,
    pub key_dir: [f32; 3],
    pub key_color: [f32; 3],
    pub fill_dir: [f32; 3],
    pub fill_color: [f32; 3],
    pub rim_dir: [f32; 3],
    pub rim_color: [f32; 3],
}

impl EnvironmentLighting {
    /// 按预设解析光照；方向在返回前归一化。
    pub fn from_preset(preset: EnvironmentPreset) -> Self {
        match preset {
            EnvironmentPreset::Studio => Self {
                ambient: 0.35,
                key_dir: [0.6, 0.8, 0.4],
                key_color: [1.0, 0.96, 0.9],
                fill_dir: [-0.7, 0.3, 0.2],
                fill_color: [0.55, 0.65, 0.85],
                rim_dir: [0.2, 0.5, -0.8],
                rim_color: [0.7, 0.75, 0.9],
            },
            EnvironmentPreset::Procedural => Self {
                ambient: 0.28,
                key_dir: [0.0, 1.0, 0.15],
                key_color: [0.9, 0.95, 1.0],
                fill_dir: [-0.4, 0.2, 0.6],
                fill_color: [0.4, 0.45, 0.55],
                rim_dir: [0.3, 0.3, -0.7],
                rim_color: [0.5, 0.5, 0.6],
            },
            EnvironmentPreset::None => Self {
                ambient: 0.12,
                key_dir: [0.0, 1.0, 0.0],
                key_color: [0.0, 0.0, 0.0],
                fill_dir: [0.0, 1.0, 0.0],
                fill_color: [0.0, 0.0, 0.0],
                rim_dir: [0.0, 1.0, 0.0],
                rim_color: [0.0, 0.0, 0.0],
            },
        }
        .normalized()
    }

    /// 程序化环境在世界方向 `dir` 上的辐射度（RGB，线性）。
    ///
    /// 供 CPU 侧漫反射辐照度卷积采样：方向光按 `(N·L)²` 衰减，叠加上下渐变天空底噪；
    /// 不加载外部 HDRI，也不做镜面预滤波 mip 链（见报告边界说明）。
    pub fn radiance(&self, dir: [f32; 3]) -> [f32; 3] {
        let d = Vec3::from_array(dir).normalize();
        if d.length() < 1e-8 {
            return [0.0; 3];
        }
        let sky = d.y.max(0.0);
        let mut out = [
            self.ambient * (0.25 + 0.45 * sky),
            self.ambient * (0.27 + 0.45 * sky),
            self.ambient * (0.30 + 0.50 * sky),
        ];
        let mut add = |light_dir: [f32; 3], light_color: [f32; 3]| {
            let t = d.dot(Vec3::from_array(light_dir)).max(0.0);
            let s = t * t;
            out[0] += light_color[0] * s;
            out[1] += light_color[1] * s;
            out[2] += light_color[2] * s;
        };
        add(self.key_dir, self.key_color);
        add(self.fill_dir, self.fill_color);
        add(self.rim_dir, self.rim_color);
        out
    }

    /// 归一化所有方向向量。
    pub fn normalized(mut self) -> Self {
        let norm = |d: [f32; 3]| Vec3::from_array(d).normalize().to_array();
        self.key_dir = norm(self.key_dir);
        self.fill_dir = norm(self.fill_dir);
        self.rim_dir = norm(self.rim_dir);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_directions_are_unit_length() {
        for preset in [
            EnvironmentPreset::Studio,
            EnvironmentPreset::Procedural,
            EnvironmentPreset::None,
        ] {
            let env = EnvironmentLighting::from_preset(preset);
            for d in [env.key_dir, env.fill_dir, env.rim_dir] {
                assert!((Vec3::from_array(d).length() - 1.0).abs() < 1e-5);
            }
        }
    }
}
