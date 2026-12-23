//! 无头 wgpu 渲染桥接：把原生场景 / 几何文档转换为 `studio-render` 的
//! [`SceneRenderData`] 并离屏输出 PNG。
//!
//! 无 adapter（CPU-only 环境）时：
//! - 命令层 `scene.render_headless` 返回明确的 `no_adapter` 错误；
//! - M4 feedback 链路把截图记为 `not_executed` + reason，不冒充渲染成功。

use std::path::Path;

use serde_json::Value;
use studio_geometry::{GeometryDocument, GeometryObject};
use studio_render::{
    AdapterInfo, Camera, EnvironmentPreset, PbrMaterial, PngRenderOutput, RenderError, RenderMesh,
    RenderVertex, Renderer, SceneRenderData, ShadingMode,
};
use studio_scene::{SceneDocument, SceneMaterial, SceneMesh};
use studio_validation::CameraSpec;

use crate::CommandError;

/// 无头截图结果：已执行（含路径 / 尺寸 / adapter）或未执行（含原因）。
pub enum HeadlessOutcome {
    Executed {
        output: PngRenderOutput,
        adapter: AdapterInfo,
    },
    NotExecuted {
        reason: String,
    },
}

impl HeadlessOutcome {
    pub fn to_value(&self) -> Value {
        match self {
            HeadlessOutcome::Executed { output, adapter } => serde_json::json!({
                "status": "executed",
                "path": output.path.display().to_string(),
                "width": output.width,
                "height": output.height,
                "bytes": output.bytes,
                "adapter": adapter_json(adapter),
            }),
            HeadlessOutcome::NotExecuted { reason } => serde_json::json!({
                "status": "not_executed",
                "reason": reason,
            }),
        }
    }
}

fn adapter_json(info: &AdapterInfo) -> Value {
    serde_json::json!({
        "name": info.name,
        "backend": info.backend,
        "device_type": info.device_type,
        "driver": info.driver,
        "is_fallback": info.is_fallback,
    })
}

fn shading_mode(raw: Option<&str>) -> ShadingMode {
    match raw.unwrap_or("pbr") {
        "clay" | "clay_matcap" => ShadingMode::ClayMatcap,
        "wireframe" => ShadingMode::Wireframe,
        "heatmap" | "cloth_heatmap" => ShadingMode::ClothHeatmap,
        _ => ShadingMode::StudioPbr,
    }
}

fn arr3(params: &Value, key: &str, fallback: [f32; 3]) -> [f32; 3] {
    params
        .get(key)
        .and_then(Value::as_array)
        .map(|a| {
            let mut out = fallback;
            for (i, v) in a.iter().enumerate().take(3) {
                out[i] = v.as_f64().unwrap_or(0.0) as f32;
            }
            out
        })
        .unwrap_or(fallback)
}

fn camera_from_params(params: &Value) -> Camera {
    let mut camera = Camera::default();
    camera.position = arr3(params, "camera_position", camera.position);
    camera.target = arr3(params, "camera_target", camera.target);
    camera.up = arr3(params, "camera_up", camera.up);
    camera
}

fn material_from_scene(m: &SceneMaterial) -> PbrMaterial {
    PbrMaterial {
        base_color: m.base_color,
        metallic: m.metallic,
        roughness: m.roughness,
        emissive: [0.0, 0.0, 0.0],
        double_sided: m.double_sided,
        ..Default::default()
    }
}

fn scene_mesh_to_render(mesh: &SceneMesh, material: Option<&SceneMaterial>) -> RenderMesh {
    let mat = material.map(material_from_scene).unwrap_or_default();
    let pos = &mesh.vertices;
    let normals = &mesh.normals;
    let uvs = &mesh.uvs;
    let verts: Vec<RenderVertex> = (0..mesh.vertex_count())
        .map(|i| RenderVertex {
            position: [pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]],
            normal: [
                normals.get(i * 3).copied().unwrap_or(0.0),
                normals.get(i * 3 + 1).copied().unwrap_or(1.0),
                normals.get(i * 3 + 2).copied().unwrap_or(0.0),
            ],
            uv: [
                uvs.get(i * 2).copied().unwrap_or(0.0),
                uvs.get(i * 2 + 1).copied().unwrap_or(0.0),
            ],
            ..Default::default()
        })
        .collect();
    RenderMesh {
        name: mesh.name.clone(),
        vertices: verts,
        indices: mesh.indices.clone(),
        material: mat,
    }
}

fn geometry_mesh_to_render(
    obj: &GeometryObject,
    material: Option<&studio_geometry::Material>,
) -> RenderMesh {
    let mat = material
        .map(|m| PbrMaterial {
            base_color: m.base_color,
            metallic: m.metallic,
            roughness: m.roughness,
            emissive: [0.0, 0.0, 0.0],
            double_sided: false,
            ..Default::default()
        })
        .unwrap_or_default();
    let pos = &obj.vertices;
    let normals = &obj.normals;
    let uvs = &obj.uvs;
    let count = pos.len() / 3;
    let verts: Vec<RenderVertex> = (0..count)
        .map(|i| RenderVertex {
            position: [pos[i * 3], pos[i * 3 + 1], pos[i * 3 + 2]],
            normal: [
                normals.get(i * 3).copied().unwrap_or(0.0),
                normals.get(i * 3 + 1).copied().unwrap_or(1.0),
                normals.get(i * 3 + 2).copied().unwrap_or(0.0),
            ],
            uv: [
                uvs.get(i * 2).copied().unwrap_or(0.0),
                uvs.get(i * 2 + 1).copied().unwrap_or(0.0),
            ],
            ..Default::default()
        })
        .collect();
    RenderMesh {
        name: obj.name.clone(),
        vertices: verts,
        indices: obj.indices.clone(),
        material: mat,
    }
}

fn build_scene_render_data(
    meshes: Vec<RenderMesh>,
    camera: Camera,
    mode: ShadingMode,
) -> SceneRenderData {
    SceneRenderData {
        meshes,
        camera,
        mode,
        environment: EnvironmentPreset::Studio,
        background: [0.08, 0.09, 0.11, 1.0],
        msaa_samples: 4,
        exposure: 1.0,
    }
}

/// 打开无头渲染器；原样返回渲染错误，由调用方区分 NoAdapter 分支。
fn open_renderer() -> Result<Renderer, RenderError> {
    Renderer::new_headless()
}

/// 把 NoAdapter 映射为命令层错误（`scene.render_headless` 用）。
fn no_adapter_error(e: &RenderError) -> CommandError {
    match e {
        RenderError::NoAdapter { backend, reason } => CommandError::new(
            "no_adapter",
            format!("无可用 GPU adapter（backend {backend}）：{reason}；未执行无头截图"),
        ),
        other => CommandError::new("render_failed", other.to_string()),
    }
}

/// 渲染原生场景文档到 PNG。
pub fn render_scene_document(
    doc: &SceneDocument,
    params: &Value,
    out_path: &Path,
) -> Result<Value, CommandError> {
    let material_by_id: std::collections::HashMap<&str, &SceneMaterial> =
        doc.materials.iter().map(|m| (m.id.as_str(), m)).collect();
    let meshes: Vec<RenderMesh> = doc
        .meshes
        .iter()
        .map(|m| {
            let mat = m
                .material
                .as_deref()
                .and_then(|id| material_by_id.get(id).copied());
            scene_mesh_to_render(m, mat)
        })
        .collect();
    let camera = camera_from_params(params);
    let mode = shading_mode(params.get("shading_mode").and_then(Value::as_str));
    let scene = build_scene_render_data(meshes, camera, mode);

    let mut renderer = open_renderer().map_err(|e| no_adapter_error(&e))?;
    let width = params.get("width").and_then(Value::as_u64).unwrap_or(256) as u32;
    let height = params.get("height").and_then(Value::as_u64).unwrap_or(256) as u32;
    let output = renderer
        .render_scene_png(&scene, width, height, out_path)
        .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
    let adapter = renderer.adapter_info().clone();
    Ok(serde_json::json!({
        "status": "executed",
        "path": output.path.display().to_string(),
        "width": output.width,
        "height": output.height,
        "bytes": output.bytes,
        "adapter": adapter_json(&adapter),
    }))
}

/// 渲染几何文档某视角到 PNG（M4 feedback 链路用）；无 adapter 时返回 NotExecuted。
pub fn render_geometry_view(
    doc: &GeometryDocument,
    cam: &CameraSpec,
    out_path: &Path,
    params: &Value,
) -> Result<HeadlessOutcome, CommandError> {
    let material_by_id: std::collections::HashMap<&str, &studio_geometry::Material> =
        doc.materials.iter().map(|m| (m.id.as_str(), m)).collect();
    let meshes: Vec<RenderMesh> = doc
        .objects
        .iter()
        .map(|o| {
            let mat = o
                .material
                .as_deref()
                .and_then(|id| material_by_id.get(id).copied());
            geometry_mesh_to_render(o, mat)
        })
        .collect();
    let camera = Camera {
        position: cam.position,
        target: cam.target,
        up: cam.up,
        fov_y: cam.fov_y_deg.to_radians(),
        near: 0.1,
        far: 100.0,
        aspect: None,
    };
    let mode = shading_mode(params.get("shading_mode").and_then(Value::as_str));
    let scene = build_scene_render_data(meshes, camera, mode);

    let mut renderer = match open_renderer() {
        Ok(r) => r,
        Err(RenderError::NoAdapter { backend, reason }) => {
            return Ok(HeadlessOutcome::NotExecuted {
                reason: format!(
                    "无可用 GPU adapter（backend {backend}）：{reason}；未执行无头截图"
                ),
            })
        }
        Err(e) => return Err(CommandError::new("render_failed", e.to_string())),
    };
    let output = renderer
        .render_scene_png(&scene, cam.width, cam.height, out_path)
        .map_err(|e| CommandError::new("render_failed", e.to_string()))?;
    let adapter = renderer.adapter_info().clone();
    Ok(HeadlessOutcome::Executed { output, adapter })
}
