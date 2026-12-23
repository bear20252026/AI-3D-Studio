//! `SceneDocument` → `studio-render` 渲染数据的真实转换桥接。
//!
//! 本模块是 viewer 侧接入层：把 `studio-scene` 解析出的网格（位置 / 索引 / 法线 /
//! UV / 蒙皮关节权重）与材质（base color / metallic / roughness / opacity / 双面 /
//! 表面类别）转换为 [`RenderMesh`] / [`SceneRenderData`]。渲染核心不反向依赖场景类型，
//! 转换规则在本模块内集中实现并可独立单测。
//!
//! 边界：
//! - 来源未提供法线时，CPU 侧按索引累加平滑法线重建，不臆造 UV / 贴图；
//! - 蒙皮关节索引与权重随顶点上传到 GPU，但骨骼矩阵求解为延后项（见 Phase 2 报告）；
//! - 表面类别由真实材质 shader 名 / 网格名 / PBR 参数判定，识别失败回 [`SurfaceKind::Generic`]，
//!   不在 shader 内对所有材质套用无条件常量肤色 / 发色。

use std::collections::HashMap;

use studio_render::{
    Camera, PbrMaterial, RenderMesh, RenderVertex, SceneRenderData, ShadingMode, SurfaceKind,
};
use studio_scene::{SceneDocument, SceneMaterial, SceneMesh};

/// 场景 → 渲染数据转换错误（CPU 侧可测，不依赖 GPU）。
#[derive(Debug, thiserror::Error)]
pub enum BridgeError {
    #[error("场景无网格，无可渲染内容")]
    EmptyScene,
    #[error("网格 `{name}` 顶点数为 0")]
    EmptyMesh { name: String },
    #[error("网格 `{name}` 顶点数据长度 {len} 不是 3 的倍数")]
    PositionMismatch { name: String, len: usize },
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
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    let h = haystack.to_lowercase();
    needles.iter().any(|n| h.contains(n))
}

/// 由真实材质 shader 名 / 网格名 / PBR 参数判定表面着色类别。
pub fn classify_surface(shader: &str, name: &str, metallic: f32, _roughness: f32) -> SurfaceKind {
    if metallic > 0.5 {
        return SurfaceKind::Metal;
    }
    if contains_any(shader, &["skin", "flesh"]) {
        return SurfaceKind::Skin;
    }
    if contains_any(
        name,
        &["skin", "face", "body", "ear", "arm", "leg", "torso"],
    ) {
        return SurfaceKind::Skin;
    }
    if contains_any(shader, &["hair"])
        || contains_any(name, &["hair", "curl", "fringe", "bang", "mane", "lock"])
    {
        return SurfaceKind::Hair;
    }
    if contains_any(shader, &["leather"])
        || contains_any(name, &["shoe", "boot", "leather", "strap"])
    {
        return SurfaceKind::Leather;
    }
    if contains_any(shader, &["woven", "cloth", "silk", "fabric", "knit", "fur"])
        || contains_any(
            name,
            &[
                "silk", "woven", "skirt", "bomber", "shell", "belt", "pocket", "sleeve", "piping",
                "neck", "camellia", "wing", "horn", "tail",
            ],
        )
    {
        return SurfaceKind::Cloth;
    }
    SurfaceKind::Generic
}

/// 场景材质 → 渲染 PBR 材质；opacity 叠入基础色 alpha，双面与表面类别如实映射。
pub fn material_from_scene(m: &SceneMaterial) -> PbrMaterial {
    let surface = classify_surface(&m.shader, &m.name, m.metallic, m.roughness);
    let mut base_color = m.base_color;
    base_color[3] = (m.opacity * base_color[3]).clamp(0.0, 1.0);
    PbrMaterial {
        base_color,
        metallic: m.metallic.clamp(0.0, 1.0),
        roughness: m.roughness.clamp(0.04, 1.0),
        emissive: [0.0, 0.0, 0.0],
        double_sided: m.double_sided,
        surface,
    }
}

fn finite_slice(values: &[f32]) -> bool {
    values.iter().all(|v| v.is_finite())
}

/// 单个场景网格 → 渲染网格；缺失法线时 CPU 侧重建平滑法线，蒙皮权重透传。
pub fn mesh_to_render(
    mesh: &SceneMesh,
    material: Option<&SceneMaterial>,
) -> Result<RenderMesh, BridgeError> {
    let name = mesh.name.clone();
    let vertex_count = mesh.vertex_count();
    if vertex_count == 0 {
        return Err(BridgeError::EmptyMesh { name });
    }
    if mesh.vertices.len() % 3 != 0 {
        return Err(BridgeError::PositionMismatch {
            name,
            len: mesh.vertices.len(),
        });
    }
    if mesh.indices.len() % 3 != 0 {
        return Err(BridgeError::IndexCount {
            name,
            len: mesh.indices.len(),
        });
    }
    let vcount = vertex_count as u32;
    for &i in &mesh.indices {
        if i >= vcount {
            return Err(BridgeError::IndexOutOfRange {
                name: name.clone(),
                index: i,
                vertices: vertex_count,
            });
        }
    }
    if !finite_slice(&mesh.vertices) {
        return Err(BridgeError::NonFinite { name: name.clone() });
    }

    let positions: Vec<[f32; 3]> = (0..vertex_count)
        .map(|i| {
            [
                mesh.vertices[i * 3],
                mesh.vertices[i * 3 + 1],
                mesh.vertices[i * 3 + 2],
            ]
        })
        .collect();

    // 法线：来源提供则沿用；否则按三角形面积累加重建平滑法线。
    let normals: Vec<[f32; 3]> = if mesh.normals.len() == mesh.vertices.len() {
        (0..vertex_count)
            .map(|i| {
                [
                    mesh.normals[i * 3],
                    mesh.normals[i * 3 + 1],
                    mesh.normals[i * 3 + 2],
                ]
            })
            .collect()
    } else {
        studio_render::math::smooth_normals(&positions, &mesh.indices)
    };

    let uvs: Vec<[f32; 2]> = if mesh.uvs.len() == vertex_count * 2 {
        (0..vertex_count)
            .map(|i| [mesh.uvs[i * 2], mesh.uvs[i * 2 + 1]])
            .collect()
    } else {
        vec![[0.0, 0.0]; vertex_count]
    };

    let skin = mesh.skin.as_ref();
    let joints: Vec<[u32; 4]> = match skin {
        Some(s) if s.joint_indices.len() == vertex_count => s.joint_indices.clone(),
        _ => vec![[0u32; 4]; vertex_count],
    };
    let weights: Vec<[f32; 4]> = match skin {
        Some(s) if s.weights.len() == vertex_count => s.weights.clone(),
        _ => vec![[0.0f32; 4]; vertex_count],
    };

    let vertices: Vec<RenderVertex> = (0..vertex_count)
        .map(|i| RenderVertex {
            position: positions[i],
            normal: normals[i],
            uv: uvs[i],
            tangent: [1.0, 0.0, 0.0],
            joints: joints[i],
            weights: weights[i],
            heat: 0.0,
        })
        .collect();

    let render_material = material.map(material_from_scene).unwrap_or_default();
    Ok(RenderMesh {
        name,
        vertices,
        indices: mesh.indices.clone(),
        material: render_material,
    })
}

/// 把整份场景文档组装为渲染数据；网格 / 索引 / 有限值校验失败时返回真实错误。
pub fn build_scene_render_data(
    doc: &SceneDocument,
    camera: Camera,
    mode: ShadingMode,
) -> Result<SceneRenderData, BridgeError> {
    if doc.meshes.is_empty() {
        return Err(BridgeError::EmptyScene);
    }
    let material_by_id: HashMap<&str, &SceneMaterial> =
        doc.materials.iter().map(|m| (m.id.as_str(), m)).collect();
    let meshes: Result<Vec<RenderMesh>, BridgeError> = doc
        .meshes
        .iter()
        .map(|m| {
            let mat = m
                .material
                .as_deref()
                .and_then(|id| material_by_id.get(id).copied());
            mesh_to_render(m, mat)
        })
        .collect();

    Ok(SceneRenderData {
        meshes: meshes?,
        camera,
        mode,
        environment: studio_render::EnvironmentPreset::Studio,
        background: [0.08, 0.09, 0.11, 1.0],
        msaa_samples: 4,
        exposure: 1.0,
    })
}

/// 场景包围盒中心与半径（供轨道相机取景）；无网格时返回 `None`。
pub fn scene_bounds(doc: &SceneDocument) -> Option<([f32; 3], f32)> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    let mut any = false;
    for mesh in &doc.meshes {
        for chunk in mesh.vertices.chunks_exact(3) {
            any = true;
            for (axis, &value) in chunk.iter().enumerate() {
                min[axis] = min[axis].min(value);
                max[axis] = max[axis].max(value);
            }
        }
    }
    if !any {
        return None;
    }
    let center = [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ];
    let radius =
        ((max[0] - min[0]).powi(2) + (max[1] - min[1]).powi(2) + (max[2] - min[2]).powi(2)).sqrt()
            * 0.5;
    Some((center, radius.max(0.1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_scene::{
        SceneMaterial, SceneMesh, SceneSkin, SceneSource, SourceFormat, SCENE_SCHEMA_VERSION,
    };

    fn source() -> SceneSource {
        SceneSource {
            path: None,
            format: SourceFormat::Glb,
            sha256: String::new(),
            bytes: 0,
            loaded_at_utc: String::new(),
        }
    }

    fn make_mesh(name: &str, positions: Vec<f32>, indices: Vec<u32>) -> SceneMesh {
        SceneMesh {
            id: format!("mesh-{name}"),
            name: name.to_string(),
            kind: "test".into(),
            vertices: positions,
            indices,
            normals: Vec::new(),
            uvs: Vec::new(),
            material: None,
            skin: None,
            morph_target_ids: Vec::new(),
            extras: serde_json::Value::Null,
        }
    }

    #[test]
    fn classifies_surface_from_shader_name_and_params() {
        assert_eq!(
            classify_surface("skin", "Body", 0.0, 0.5),
            SurfaceKind::Skin
        );
        assert_eq!(
            classify_surface("woven", "Silk · Left curls", 0.0, 0.6),
            SurfaceKind::Hair
        );
        assert_eq!(
            classify_surface("leather", "Lilac high tops", 0.0, 0.5),
            SurfaceKind::Leather
        );
        assert_eq!(
            classify_surface("woven", "Bomber / Sleeve", 0.0, 0.7),
            SurfaceKind::Cloth
        );
        assert_eq!(
            classify_surface("pbr", "Metal plate", 0.9, 0.3),
            SurfaceKind::Metal
        );
        assert_eq!(
            classify_surface("pbr", "Prop", 0.0, 0.5),
            SurfaceKind::Generic
        );
    }

    #[test]
    fn material_maps_opacity_metallic_roughness_and_double_sided() {
        let mat = SceneMaterial {
            id: "m1".into(),
            name: "Silk".into(),
            base_color: [0.8, 0.2, 0.2, 1.0],
            metallic: 0.2,
            roughness: 0.7,
            opacity: 0.5,
            double_sided: true,
            shader: "woven".into(),
            maps: Default::default(),
        };
        let pbr = material_from_scene(&mat);
        assert!((pbr.base_color[3] - 0.5).abs() < 1e-6);
        assert!((pbr.metallic - 0.2).abs() < 1e-6);
        assert!((pbr.roughness - 0.7).abs() < 1e-6);
        assert!(pbr.double_sided);
        assert_eq!(pbr.surface, SurfaceKind::Cloth);
    }

    #[test]
    fn mesh_conversion_preserves_geometry_and_rebuilds_normals() {
        // 等腰三角形，位于 z=0 平面。
        let positions = vec![-1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 2];
        let mesh = make_mesh("tri", positions, indices);
        let render = mesh_to_render(&mesh, None).expect("应转换成功");
        assert_eq!(render.vertex_count(), 3);
        assert_eq!(render.triangle_count(), 1);
        assert_eq!(render.indices, vec![0, 1, 2]);
        // 重建法线应朝向 +z 且有限。
        for v in &render.vertices {
            assert!(v.normal.iter().all(|n| n.is_finite()));
            assert!(v.normal[2].abs() > 0.9);
        }
    }

    #[test]
    fn mesh_conversion_passes_skin_joints_and_weights() {
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = vec![0u32, 1, 2];
        let mut mesh = make_mesh("skinned", positions, indices);
        mesh.skin = Some(SceneSkin {
            joints: vec!["j0".into(), "j1".into(), "j2".into()],
            joint_indices: vec![[0, 1, 0, 0], [1, 0, 0, 0], [0, 0, 1, 0]],
            weights: vec![
                [0.7, 0.3, 0.0, 0.0],
                [0.6, 0.4, 0.0, 0.0],
                [0.5, 0.5, 0.0, 0.0],
            ],
        });
        let render = mesh_to_render(&mesh, None).expect("蒙皮网格应转换成功");
        assert_eq!(render.vertices[0].joints, [0, 1, 0, 0]);
        assert!((render.vertices[0].weights[0] - 0.7).abs() < 1e-6);
        assert_eq!(render.vertices[1].joints[0], 1);
    }

    #[test]
    fn mesh_conversion_rejects_bad_index_and_non_finite() {
        let positions = vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let bad = make_mesh("bad", positions.clone(), vec![0u32, 1, 9]);
        assert!(matches!(
            mesh_to_render(&bad, None),
            Err(BridgeError::IndexOutOfRange { .. })
        ));

        let nan = make_mesh(
            "nan",
            vec![f32::NAN, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            vec![0, 1, 2],
        );
        assert!(matches!(
            mesh_to_render(&nan, None),
            Err(BridgeError::NonFinite { .. })
        ));
    }

    #[test]
    fn build_scene_rejects_empty_document() {
        let doc = SceneDocument {
            schema_version: SCENE_SCHEMA_VERSION,
            source: source(),
            meshes: Vec::new(),
            materials: Vec::new(),
            skeleton: None,
            morph_targets: Vec::new(),
            animations: Vec::new(),
            attachments: Vec::new(),
            contract: Default::default(),
        };
        assert!(matches!(
            build_scene_render_data(&doc, Camera::default(), ShadingMode::StudioPbr),
            Err(BridgeError::EmptyScene)
        ));
    }

    #[test]
    fn build_scene_maps_each_mesh_to_bound_material() {
        let mat = SceneMaterial {
            id: "mat-1".into(),
            name: "Silk".into(),
            base_color: [0.9, 0.8, 0.7, 1.0],
            metallic: 0.0,
            roughness: 0.6,
            opacity: 1.0,
            double_sided: true,
            shader: "woven".into(),
            maps: Default::default(),
        };
        let mut mesh = make_mesh(
            "part",
            vec![0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            vec![0, 1, 2],
        );
        mesh.material = Some("mat-1".into());
        let doc = SceneDocument {
            schema_version: SCENE_SCHEMA_VERSION,
            source: source(),
            meshes: vec![mesh],
            materials: vec![mat],
            skeleton: None,
            morph_targets: Vec::new(),
            animations: Vec::new(),
            attachments: Vec::new(),
            contract: Default::default(),
        };
        let scene = build_scene_render_data(&doc, Camera::default(), ShadingMode::StudioPbr)
            .expect("应组装成功");
        assert_eq!(scene.meshes.len(), 1);
        assert_eq!(scene.meshes[0].material.surface, SurfaceKind::Cloth);
        assert!(scene.meshes[0].material.double_sided);
    }
}
