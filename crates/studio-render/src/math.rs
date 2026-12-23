//! 渲染所需的最小线性代数与色调映射工具（纯 CPU，可独立单测）。
//!
//! 矩阵按列主序（column-major）存储，与 wgpu / WGSL 的 `mat4x4<f32>` 布局一致。
//! 本模块不依赖任何图形后端，方便在无 GPU 环境下对相机、投影与色调映射做单元测试。

/// 三维向量。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Vec3 = Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn from_array(a: [f32; 3]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
        }
    }

    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub fn dot(self, other: Vec3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.y * other.z - self.z * other.y,
            y: self.z * other.x - self.x * other.z,
            z: self.x * other.y - self.y * other.x,
        }
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalize(self) -> Vec3 {
        let len = self.length();
        if len < 1e-8 {
            return Vec3::ZERO;
        }
        self.scale(1.0 / len)
    }

    pub fn scale(self, s: f32) -> Vec3 {
        Vec3 {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }

    pub fn add(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x + other.x,
            y: self.y + other.y,
            z: self.z + other.z,
        }
    }

    pub fn sub(self, other: Vec3) -> Vec3 {
        Vec3 {
            x: self.x - other.x,
            y: self.y - other.y,
            z: self.z - other.z,
        }
    }

    pub fn lerp(self, other: Vec3, t: f32) -> Vec3 {
        self.scale(1.0 - t).add(other.scale(t))
    }
}

/// 列主序 4×4 矩阵（16 个 `f32`）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mat4(pub [f32; 16]);

impl Mat4 {
    pub fn identity() -> Self {
        Self([
            1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
        ])
    }

    /// 右手系、深度区间 [0,1]（wgpu 裁剪空间约定）的透视投影矩阵。
    pub fn perspective(fov_y_rad: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_y_rad * 0.5).tan();
        let nf = 1.0 / (near - far);
        let mut m = [0.0f32; 16];
        m[0] = f / aspect;
        m[5] = f;
        m[10] = far * nf;
        m[11] = -1.0;
        m[14] = near * far * nf;
        Self(m)
    }

    /// 右手系观察矩阵：从 `eye` 看向 `target`，`up` 为参考上方向。
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let forward = eye.sub(target).normalize();
        let right = up.cross(forward).normalize();
        let upv = forward.cross(right);

        let mut m = [0.0f32; 16];
        // 旋转部分（行向量）
        m[0] = right.x;
        m[1] = upv.x;
        m[2] = forward.x;
        m[4] = right.y;
        m[5] = upv.y;
        m[6] = forward.y;
        m[8] = right.z;
        m[9] = upv.z;
        m[10] = forward.z;
        // 平移部分
        m[3] = -right.dot(eye);
        m[7] = -upv.dot(eye);
        m[11] = -forward.dot(eye);
        m[15] = 1.0;
        Self(m)
    }

    /// 矩阵乘法 `a * b`（列主序）。
    pub fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
        let mut out = [0.0f32; 16];
        for col in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += a.0[k * 4 + row] * b.0[col * 4 + k];
                }
                out[col * 4 + row] = sum;
            }
        }
        Self(out)
    }
}

/// ACES（Narkowicz 近似）色调映射，输入线性 HDR 亮度，输出约定在 [0,1]。
///
/// 与 WGSL 片段着色器中的 `aces_tonemap` 保持同一套近似，方便在 CPU 侧验证曲线。
pub fn aces_tonemap(x: f32) -> f32 {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    let v = (x * (a * x + b)) / (x * (c * x + d) + e);
    v.clamp(0.0, 1.0)
}

/// 线性 → sRGB 近似（不带 gamma 查表，供 CPU 侧比对输出颜色）。
pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

/// 轴对齐包围盒。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

impl Aabb {
    pub fn center(&self) -> Vec3 {
        self.min.lerp(self.max, 0.5)
    }

    pub fn contains(&self, p: Vec3) -> bool {
        p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }
}

/// 把分量裁剪到 [lo, hi]。
pub fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    v.clamp(lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mat4_identity_multiplies_like_identity() {
        let v = [1.0f32, 2.0, 3.0, 1.0];
        let m = Mat4::identity();
        let mut out = [0.0f32; 4];
        for (i, o) in out.iter_mut().enumerate() {
            *o = (0..4).map(|k| m.0[k * 4 + i] * v[k]).sum::<f32>();
        }
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[1] - 2.0).abs() < 1e-6);
        assert!((out[2] - 3.0).abs() < 1e-6);
    }

    #[test]
    fn look_at_basis_is_orthonormal() {
        let eye = Vec3::new(3.0, 2.0, 4.0);
        let target = Vec3::new(0.0, 1.0, 0.0);
        let up = Vec3::new(0.0, 1.0, 0.0);
        let view = Mat4::look_at(eye, target, up);
        // 旋转列向量长度应为 1，且互相正交。
        let right = Vec3::new(view.0[0], view.0[4], view.0[8]);
        let upv = Vec3::new(view.0[1], view.0[5], view.0[9]);
        let fwd = Vec3::new(view.0[2], view.0[6], view.0[10]);
        assert!(right.length() - 1.0 < 1e-5);
        assert!(upv.length() - 1.0 < 1e-5);
        assert!(fwd.length() - 1.0 < 1e-5);
        assert!(right.dot(upv).abs() < 1e-5);
        assert!(right.dot(fwd).abs() < 1e-5);
    }

    #[test]
    fn perspective_frustum_maps_center_into_clip_space() {
        let proj = Mat4::perspective(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
        // 光轴上 z=-5 的点：x=y=0，裁剪空间 w = 5。
        let eye = [0.0f32, 0.0, -5.0, 1.0];
        let mut clip = [0.0f32; 4];
        for (i, o) in clip.iter_mut().enumerate() {
            *o = (0..4).map(|k| proj.0[k * 4 + i] * eye[k]).sum::<f32>();
        }
        assert!(clip[3] > 0.0);
        let ndc_z = clip[2] / clip[3];
        assert!((0.0..=1.0).contains(&ndc_z), "零至一深度区间: {ndc_z}");
    }

    #[test]
    fn aces_keeps_output_in_range_and_monotonic() {
        let mut prev = 0.0;
        for i in 0..=100 {
            let x = i as f32 * 0.1;
            let y = aces_tonemap(x);
            assert!((0.0..=1.0).contains(&y), "ACES 输出越界: {y}");
            assert!(y >= prev - 1e-6, "ACES 曲线应单调");
            prev = y;
        }
        // 白场（x=1）映射到接近 1，纯黑保持 0。
        assert!(aces_tonemap(0.0).abs() < 1e-6);
        assert!(aces_tonemap(1.0) > 0.8);
        // 超亮 HDR 输入不应溢出到 >1。
        assert!(aces_tonemap(100.0) <= 1.0);
    }
}
