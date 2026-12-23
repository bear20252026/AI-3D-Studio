//! 与 `studio-scene` 解耦的场景/网格渲染数据类型。
//!
//! 后续接入 `studio-scene` / `studio-geometry` 时，只需把既有网格转换为
//! [`RenderMesh`]；渲染核心不反向依赖场景 crate。

use crate::math::{Aabb, Vec3};

/// 四种 shading 模式（Issue #13 Phase 2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShadingMode {
    /// Studio PBR：metallic-roughness BRDF + IBL 近似 + ACES。
    #[default]
    StudioPbr,
    /// Clay Matcap：素模 clay 色 + 包裹漫反射 + 边缘光近似。
    ClayMatcap,
    /// Wireframe：三角形边列表线框。
    Wireframe,
    /// Cloth Collision Heatmap：逐顶点碰撞压力热力图。
    ClothHeatmap,
}

impl ShadingMode {
    pub fn label(self) -> &'static str {
        match self {
            ShadingMode::StudioPbr => "Studio PBR",
            ShadingMode::ClayMatcap => "Clay Matcap",
            ShadingMode::Wireframe => "Wireframe",
            ShadingMode::ClothHeatmap => "Cloth Collision Heatmap",
        }
    }

    pub fn all() -> &'static [ShadingMode] {
        &[
            ShadingMode::StudioPbr,
            ShadingMode::ClayMatcap,
            ShadingMode::Wireframe,
            ShadingMode::ClothHeatmap,
        ]
    }
}

/// 表面着色类别：由桥接层根据真实材质 shader 名称 / 网格名 / PBR 参数判定，
/// shader 按类别选择近似着色路径；未识别时回 [`SurfaceKind::Generic`]，
/// 不得在 shader 内对所有材质套用无条件常量肤色/发色。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SurfaceKind {
    /// 通用 PBR（默认）。
    #[default]
    Generic,
    /// 皮肤：包裹漫反射 + 温和次表面散射色调 + 宽高光。
    Skin,
    /// 发丝：沿切线的双高光近似。
    Hair,
    /// 布料：高粗糙度漫反射 + 掠角光泽（sheen）近似。
    Cloth,
    /// 皮革：中等粗糙度 + 较清晰高光。
    Leather,
    /// 金属：金属度驱动的镜面反射。
    Metal,
}

impl SurfaceKind {
    pub fn label(self) -> &'static str {
        match self {
            SurfaceKind::Generic => "通用",
            SurfaceKind::Skin => "皮肤",
            SurfaceKind::Hair => "发丝",
            SurfaceKind::Cloth => "布料",
            SurfaceKind::Leather => "皮革",
            SurfaceKind::Metal => "金属",
        }
    }

    pub fn as_u8(self) -> u8 {
        match self {
            SurfaceKind::Generic => 0,
            SurfaceKind::Skin => 1,
            SurfaceKind::Hair => 2,
            SurfaceKind::Cloth => 3,
            SurfaceKind::Leather => 4,
            SurfaceKind::Metal => 5,
        }
    }

    pub fn from_u8(value: u8) -> Self {
        match value {
            1 => SurfaceKind::Skin,
            2 => SurfaceKind::Hair,
            3 => SurfaceKind::Cloth,
            4 => SurfaceKind::Leather,
            5 => SurfaceKind::Metal,
            _ => SurfaceKind::Generic,
        }
    }
}

/// 程序化环境 / IBL 预设（内置，不依赖外部 HDR 文件）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EnvironmentPreset {
    /// 影棚三点光（主光 + 补光 + 轮廓光）+ 柔和环境辐照度。
    #[default]
    Studio,
    /// 程序化渐变天空（上亮下暗，方向光来自顶部）。
    Procedural,
    /// 仅环境光，无方向光。
    None,
}

/// PBR metallic-roughness 材质参数。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PbrMaterial {
    /// 基础色（线性 RGBA，alpha 暂用于透明占位）。
    pub base_color: [f32; 4],
    /// 金属度 0..=1。
    pub metallic: f32,
    /// 粗糙度 0..=1。
    pub roughness: f32,
    /// 自发光颜色（线性 RGB）。
    pub emissive: [f32; 3],
    /// 双面渲染（布料/薄片）。
    pub double_sided: bool,
    /// 表面着色类别（由真实场景材质判定，驱动 shader 分支）。
    pub surface: SurfaceKind,
}

impl Default for PbrMaterial {
    fn default() -> Self {
        Self {
            base_color: [0.8, 0.78, 0.75, 1.0],
            metallic: 0.0,
            roughness: 0.6,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
            surface: SurfaceKind::Generic,
        }
    }
}

impl PbrMaterial {
    pub fn clay() -> Self {
        Self {
            base_color: [0.72, 0.6, 0.5, 1.0],
            metallic: 0.0,
            roughness: 0.9,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
            surface: SurfaceKind::Generic,
        }
    }

    /// 把金属度/粗糙度裁剪到合法区间，返回修正后的材质。
    pub fn clamped(mut self) -> Self {
        self.metallic = self.metallic.clamp(0.0, 1.0);
        self.roughness = self.roughness.clamp(0.04, 1.0);
        self.base_color[3] = self.base_color[3].clamp(0.0, 1.0);
        self
    }
}

/// 单个渲染顶点。关节/权重为可选绑定：未使用的关节权重为 0。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RenderVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub tangent: [f32; 3],
    /// 最多 4 个关节索引（未使用时为 0）。
    pub joints: [u32; 4],
    /// 对应关节权重（未使用时为 0，绑定顶点权重和 ≈ 1）。
    pub weights: [f32; 4],
    /// 布料碰撞压力标量（0..=1），仅热力图模式使用。
    pub heat: f32,
}

impl Default for RenderVertex {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            uv: [0.0; 2],
            tangent: [1.0, 0.0, 0.0],
            joints: [0; 4],
            weights: [0.0; 4],
            heat: 0.0,
        }
    }
}

/// 一个可渲染网格（位置/法线/UV/切线/索引/材质/可选皮肤）。
#[derive(Debug, Clone, PartialEq)]
pub struct RenderMesh {
    pub name: String,
    pub vertices: Vec<RenderVertex>,
    pub indices: Vec<u32>,
    pub material: PbrMaterial,
}

impl RenderMesh {
    pub fn new(
        name: impl Into<String>,
        vertices: Vec<RenderVertex>,
        indices: Vec<u32>,
        material: PbrMaterial,
    ) -> Self {
        Self {
            name: name.into(),
            vertices,
            indices,
            material,
        }
    }

    /// 由位置/法线/UV 数组构造（切线、皮肤、热力值取默认值）。
    pub fn from_position_normal_uv(
        name: impl Into<String>,
        positions: &[[f32; 3]],
        normals: &[[f32; 3]],
        uvs: &[[f32; 2]],
        indices: &[u32],
        material: PbrMaterial,
    ) -> Self {
        let vertices = positions
            .iter()
            .enumerate()
            .map(|(i, p)| RenderVertex {
                position: *p,
                normal: normals.get(i).copied().unwrap_or([0.0, 1.0, 0.0]),
                uv: uvs.get(i).copied().unwrap_or([0.0, 0.0]),
                ..Default::default()
            })
            .collect();
        Self {
            name: name.into(),
            vertices,
            indices: indices.to_vec(),
            material,
        }
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// 提取去重后的三角形边列表（线框模式用）。
    pub fn wireframe_edges(&self) -> Vec<[u32; 2]> {
        let mut edges: Vec<[u32; 2]> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for tri in self.indices.chunks_exact(3) {
            let pairs = [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])];
            for (a, b) in pairs {
                let key = if a < b { (a, b) } else { (b, a) };
                if seen.insert(key) {
                    edges.push([key.0, key.1]);
                }
            }
        }
        edges
    }

    /// 网格轴对齐包围盒（无顶点时返回 `None`）。
    pub fn aabb(&self) -> Option<Aabb> {
        let mut min = Vec3::new(f32::INFINITY, f32::INFINITY, f32::INFINITY);
        let mut max = Vec3::new(f32::NEG_INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
        if self.vertices.is_empty() {
            return None;
        }
        for v in &self.vertices {
            let p = Vec3::from_array(v.position);
            min = Vec3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = Vec3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
        Some(Aabb { min, max })
    }

    /// 占位单位立方体（供无头预览 / 测试使用）。
    pub fn unit_cube(name: impl Into<String>, material: PbrMaterial) -> Self {
        let s = 0.5f32;
        let positions = [
            [-s, -s, -s],
            [s, -s, -s],
            [s, s, -s],
            [-s, s, -s],
            [-s, -s, s],
            [s, -s, s],
            [s, s, s],
            [-s, s, s],
        ];
        let normals = [
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, -1.0, 0.0],
        ];
        let indices = [
            0, 1, 2, 0, 2, 3, // back
            4, 6, 5, 4, 7, 6, // front
            1, 5, 6, 1, 6, 2, // right
            0, 3, 7, 0, 7, 4, // left
            3, 2, 6, 3, 6, 7, // top
            0, 4, 5, 0, 5, 1, // bottom
        ];
        let mut verts: Vec<RenderVertex> = positions
            .iter()
            .map(|p| RenderVertex {
                position: *p,
                ..Default::default()
            })
            .collect();
        // 简单按面分配法线（测试占位用，不追求平滑法线）。
        for (face, chunk) in indices.chunks_exact(3).enumerate() {
            let n = normals[face % normals.len()];
            for &i in chunk {
                verts[i as usize].normal = n;
            }
        }
        Self {
            name: name.into(),
            vertices: verts,
            indices: indices.to_vec(),
            material,
        }
    }
}

/// 相机（观察点 + 目标点 + 上方向 + 透视参数）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    /// 垂直视场角（弧度）。
    pub fov_y: f32,
    pub near: f32,
    pub far: f32,
    /// 宽高比缺省值（渲染时会被输出尺寸覆盖）。
    pub aspect: Option<f32>,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: [3.0, 2.0, 4.0],
            target: [0.0, 0.0, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y: std::f32::consts::FRAC_PI_4,
            near: 0.1,
            far: 100.0,
            aspect: None,
        }
    }
}

/// 一次渲染调用的完整场景数据。
#[derive(Debug, Clone, PartialEq)]
pub struct SceneRenderData {
    pub meshes: Vec<RenderMesh>,
    pub camera: Camera,
    pub mode: ShadingMode,
    pub environment: EnvironmentPreset,
    /// 背景色（线性 RGBA）。
    pub background: [f32; 4],
    /// MSAA 采样数（1 = 关闭 MSAA）。
    pub msaa_samples: u32,
    /// 曝光倍率。
    pub exposure: f32,
}

impl Default for SceneRenderData {
    fn default() -> Self {
        Self {
            meshes: Vec::new(),
            camera: Camera::default(),
            mode: ShadingMode::StudioPbr,
            environment: EnvironmentPreset::Studio,
            background: [0.08, 0.09, 0.11, 1.0],
            msaa_samples: 4,
            exposure: 1.0,
        }
    }
}

/// 场景数据校验错误（CPU 侧可测，不依赖 GPU）。
#[derive(Debug, thiserror::Error)]
pub enum RenderDataError {
    #[error("网格 `{name}` 顶点数为 0")]
    EmptyMesh { name: String },
    #[error("网格 `{name}` 索引数 {len} 不是 3 的倍数")]
    IndexCount { name: String, len: usize },
    #[error("网格 `{name}` 索引越界: {index} >= {vertices}")]
    IndexOutOfRange {
        name: String,
        index: u32,
        vertices: usize,
    },
    #[error("网格 `{name}` 含非有限值")]
    NonFinite { name: String },
    #[error("MSAA 采样数 {samples} 不被支持（1 或 2/4/8）")]
    MsaaSamples { samples: u32 },
}

impl SceneRenderData {
    /// 校验网格/索引/有限值/MSAA 配置；通过后才可进入渲染管线。
    pub fn validate(&self) -> Result<(), RenderDataError> {
        if !matches!(self.msaa_samples, 1 | 2 | 4 | 8) {
            return Err(RenderDataError::MsaaSamples {
                samples: self.msaa_samples,
            });
        }
        for mesh in &self.meshes {
            let name = mesh.name.clone();
            if mesh.vertices.is_empty() {
                return Err(RenderDataError::EmptyMesh { name });
            }
            if mesh.indices.len() % 3 != 0 {
                return Err(RenderDataError::IndexCount {
                    name,
                    len: mesh.indices.len(),
                });
            }
            let vcount = mesh.vertices.len() as u32;
            for &i in &mesh.indices {
                if i >= vcount {
                    return Err(RenderDataError::IndexOutOfRange {
                        name: name.clone(),
                        index: i,
                        vertices: mesh.vertices.len(),
                    });
                }
            }
            for v in &mesh.vertices {
                let finite = v
                    .position
                    .iter()
                    .chain(v.normal.iter())
                    .chain(v.uv.iter())
                    .chain(v.tangent.iter())
                    .all(|c| c.is_finite())
                    && v.weights.iter().all(|w| w.is_finite())
                    && v.heat.is_finite();
                if !finite {
                    return Err(RenderDataError::NonFinite { name });
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_fills_defaults_and_counts() {
        let positions = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.0, 0.5, 0.0]];
        let indices = [0u32, 1, 2];
        let mesh = RenderMesh::from_position_normal_uv(
            "tri",
            &positions,
            &[],
            &[],
            &indices,
            PbrMaterial::default(),
        );
        assert_eq!(mesh.vertex_count(), 3);
        assert_eq!(mesh.triangle_count(), 1);
        assert_eq!(mesh.wireframe_edges().len(), 3);
        let aabb = mesh.aabb().expect("aabb");
        assert!((aabb.min.x + 0.5).abs() < 1e-6);
        assert!((aabb.max.y - 0.5).abs() < 1e-6);
    }

    #[test]
    fn wireframe_edges_dedup_shared_edges() {
        let mesh = RenderMesh::unit_cube("cube", PbrMaterial::default());
        let edges = mesh.wireframe_edges();
        // 立方体 12 条边界边 + 6 条三角剖分对角线 = 18 条唯一边。
        assert_eq!(edges.len(), 18);
    }

    #[test]
    fn validate_rejects_bad_index_and_samples() {
        let mut scene = SceneRenderData::default();
        scene
            .meshes
            .push(RenderMesh::unit_cube("cube", PbrMaterial::default()));
        scene.validate().expect("占位立方体应通过");

        let mut bad = scene.clone();
        bad.meshes[0].indices[0] = 999;
        assert!(matches!(
            bad.validate(),
            Err(RenderDataError::IndexOutOfRange { .. })
        ));

        bad = scene.clone();
        bad.msaa_samples = 3;
        assert!(matches!(
            bad.validate(),
            Err(RenderDataError::MsaaSamples { .. })
        ));
    }

    #[test]
    fn material_clamp_keeps_legal_range() {
        let m = PbrMaterial {
            metallic: 1.7,
            roughness: -0.2,
            ..Default::default()
        }
        .clamped();
        assert!((m.metallic - 1.0).abs() < 1e-6);
        assert!(m.roughness >= 0.04);
    }
}
