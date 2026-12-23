//! `.humanoit` 只读导入（复用 `studio-project` 归档校验与解析）。
//!
//! 已对 `output/Lilia-Contact.humanoit` 只读核对的实际字段：
//! - `project.json`：version / engine / preset / name / look.renderStyle / look.animeFace /
//!   attachments（5 个参考图，id 即 `assets/<sha256>`）/ wardrobeHash 等；
//! - `wardrobe.json`：24 个 `items[]`，每个 item 含 `regions{}` 材质（color/opacity/roughness/
//!   metalness/shader/各类贴图字段，本次样本贴图字段为空串）与 `geometry.parts[]`；
//! - 每个 part 仅含 `positions` + `indices` + `region`；**不含** normals / UV / 骨骼 /
//!   蒙皮权重 / morph target / 动画曲线；贴图字段存在但为空。
//!
//! 本加载器不写回归档；缺失字段在 [`SceneContract`] 中明确标注为未嵌入，不做臆造补全。

use std::path::Path;

use rayon::prelude::*;
use serde_json::Value;
use studio_project::{HumanoitArchive, ZipEntry};

use crate::error::SceneError;
use crate::model::{
    LoadPhase, LoadProgress, SceneAttachment, SceneContract, SceneDocument, SceneMaterial,
    SceneMesh, SceneSource, SourceFormat,
};

pub(crate) fn now_utc() -> String {
    #[derive(serde::Serialize)]
    struct T {
        t: u64,
    }
    // 不依赖时钟 crate；用 UNIX 时间戳即可作为来源时间标记。
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    serde_json::to_string(&T { t }).unwrap_or_default()
}

fn parse_hex_color(s: &str) -> Option<[f32; 4]> {
    let t = s.trim().strip_prefix('#')?;
    let (r, g, b, a) = match t.len() {
        6 => (
            u8::from_str_radix(&t[0..2], 16).ok()?,
            u8::from_str_radix(&t[2..4], 16).ok()?,
            u8::from_str_radix(&t[4..6], 16).ok()?,
            255u8,
        ),
        8 => (
            u8::from_str_radix(&t[0..2], 16).ok()?,
            u8::from_str_radix(&t[2..4], 16).ok()?,
            u8::from_str_radix(&t[4..6], 16).ok()?,
            u8::from_str_radix(&t[6..8], 16).ok()?,
        ),
        _ => return None,
    };
    Some([
        r as f32 / 255.0,
        g as f32 / 255.0,
        b as f32 / 255.0,
        a as f32 / 255.0,
    ])
}

struct ItemMaterial {
    id: String,
    name: String,
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    opacity: f32,
    shader: String,
}

fn material_for_item(item: &Value, fallback_name: &str) -> ItemMaterial {
    let item_id = item.get("id").and_then(Value::as_str).unwrap_or("unknown");
    let mat_id = format!("mat:humanoit:{item_id}");
    let regions = item.get("regions").and_then(Value::as_object);
    let mut base_color = [0.75, 0.75, 0.80, 1.0];
    let mut metallic = 0.0f32;
    let mut roughness = 0.5f32;
    let mut opacity = 1.0f32;
    let mut shader = String::new();
    if let Some(regions) = regions {
        if let Some(mat) = regions.values().find_map(|r| r.get("material")) {
            if let Some(c) = mat
                .get("color")
                .and_then(Value::as_str)
                .and_then(parse_hex_color)
            {
                base_color = c;
            }
            roughness = mat.get("roughness").and_then(Value::as_f64).unwrap_or(0.5) as f32;
            metallic = mat.get("metalness").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            opacity = mat.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
            shader = mat
                .get("shader")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
        }
    }
    ItemMaterial {
        id: mat_id,
        name: fallback_name.to_string(),
        base_color,
        metallic,
        roughness,
        opacity,
        shader,
    }
}

/// 解析 `.humanoit` 归档为 [`SceneDocument`]（缓存包装由 `crate::load_humanoit` 提供）。
pub fn parse_humanoit(
    path: &Path,
    source_sha256: &str,
    source_len: u64,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    progress(LoadProgress::new(
        LoadPhase::ReadSource,
        12,
        "读取 .humanoit 归档",
    ));
    let bytes = std::fs::read(path)
        .map_err(|e| SceneError::new("io", format!("读取归档失败 {}: {e}", path.display())))?;

    progress(LoadProgress::new(
        LoadPhase::Verify,
        18,
        "校验 ZIP / CRC / 资产哈希",
    ));
    let archive = HumanoitArchive::from_bytes(&bytes)
        .map_err(|e| SceneError::new("humanoit_invalid", format!("归档校验失败: {e}")))?;

    progress(LoadProgress::new(
        LoadPhase::Parse,
        28,
        "解析 wardrobe 与项目元数据",
    ));
    let items = archive
        .wardrobe
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| SceneError::new("humanoit_schema", "wardrobe.json 缺少 items 数组"))?;

    // 并行构建各 item 的材质与网格，再按原始顺序收拢。
    progress(LoadProgress::new(
        LoadPhase::BuildMeshes,
        50,
        "并行构建衣柜网格",
    ));
    let per_item: Vec<(ItemMaterial, Vec<SceneMesh>)> = items
        .par_iter()
        .map(|item| {
            let item_id = item.get("id").and_then(Value::as_str).unwrap_or("unknown");
            let item_name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Humanoit item");
            let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
            let mat = material_for_item(item, item_name);
            let mut meshes = Vec::new();
            if let Some(parts) = item.pointer("/geometry/parts").and_then(Value::as_array) {
                for (part_idx, part) in parts.iter().enumerate() {
                    let region = part.get("region").and_then(Value::as_str).unwrap_or("part");
                    let positions =
                        part.get("positions")
                            .and_then(Value::as_array)
                            .ok_or_else(|| {
                                SceneError::new(
                                    "humanoit_geometry",
                                    format!("{item_id} part {part_idx} 缺少 positions"),
                                )
                            })?;
                    let indices =
                        part.get("indices")
                            .and_then(Value::as_array)
                            .ok_or_else(|| {
                                SceneError::new(
                                    "humanoit_geometry",
                                    format!("{item_id} part {part_idx} 缺少 indices"),
                                )
                            })?;
                    let vertices: Result<Vec<f32>, SceneError> = positions
                        .iter()
                        .map(|v| {
                            let n = v.as_f64().ok_or_else(|| {
                                SceneError::new("humanoit_geometry", "positions 含非数值")
                            })?;
                            Ok(n as f32)
                        })
                        .collect();
                    let vertices = vertices?;
                    let idx: Result<Vec<u32>, SceneError> = indices
                        .iter()
                        .map(|v| {
                            let n = v.as_u64().ok_or_else(|| {
                                SceneError::new("humanoit_geometry", "indices 含非整数")
                            })?;
                            Ok(n as u32)
                        })
                        .collect();
                    let idx = idx?;
                    let extras = serde_json::json!({
                        "item_id": item_id,
                        "item_type": item_type,
                        "region": region,
                        "part_index": part_idx,
                    });
                    meshes.push(SceneMesh {
                        id: format!("obj:humanoit:{item_id}:part-{part_idx}"),
                        name: format!("{item_name} [{region}] #{part_idx}"),
                        kind: "humanoit_wardrobe_part".into(),
                        vertices,
                        indices: idx,
                        normals: Vec::new(),
                        uvs: Vec::new(),
                        material: Some(mat.id.clone()),
                        skin: None,
                        morph_target_ids: Vec::new(),
                        extras,
                    });
                }
            }
            Ok::<_, SceneError>((mat, meshes))
        })
        .collect::<Result<Vec<_>, _>>()?;

    progress(LoadProgress::new(
        LoadPhase::BindMaterials,
        68,
        "收拢材质与附件",
    ));
    let mut materials = Vec::with_capacity(per_item.len());
    let mut meshes = Vec::new();
    for (mat, item_meshes) in per_item {
        materials.push(SceneMaterial {
            id: mat.id,
            name: mat.name,
            base_color: mat.base_color,
            metallic: mat.metallic,
            roughness: mat.roughness,
            opacity: mat.opacity,
            double_sided: true,
            shader: mat.shader,
            maps: Default::default(),
        });
        meshes.extend(item_meshes);
    }

    // 附件：归档内 assets/<sha256> 二进制（参考图）。
    let entries: Vec<ZipEntry> = studio_project::read_zip(&bytes)
        .map_err(|e| SceneError::new("humanoit_archive", format!("归档二次读取失败: {e}")))?;
    let attachments: Vec<SceneAttachment> = entries
        .iter()
        .filter_map(|e| {
            let hash = e.name.strip_prefix("assets/")?;
            if hash.len() != 64 {
                return None;
            }
            Some(SceneAttachment {
                id: format!("att:humanoit:{hash}"),
                kind: "reference_image".into(),
                sha256: hash.to_string(),
                mime: "application/octet-stream".into(),
                bytes: e.data.clone(),
            })
        })
        .collect();

    let summary = &archive.summary;
    let contract = SceneContract {
        skeleton_embedded: false,
        skin_weights_embedded: false,
        morph_targets_embedded: false,
        normals_embedded: false,
        uvs_embedded: false,
        textures_embedded: false,
        animations_embedded: false,
        writable_back: false,
        notes: vec![
            format!("归档内含 {} 个衣柜条目、{} 个网格 part、{} 顶点、{} 三角形。",
                summary.wardrobe_items, summary.geometry_parts, summary.geometry_vertices, summary.geometry_triangles),
            "part 仅提供 positions + indices；法线 / UV / 骨骼 / 蒙皮权重 / morph target 由运行期模拟或外部资产提供，本归档未嵌入。".into(),
            "regions.material 提供 color/opacity/roughness/metalness/shader；colorMap/normalMap 等贴图字段在本次样本中为空串，未解析到内嵌贴图。".into(),
            "原 .humanoit 严格只读；扩展对象 / 骨骼 / revision 只能写入 sidecar 或新文档，不写回归档。".into(),
        ],
        unsupported: vec![
            "runtime skeleton / bind pose".into(),
            "per-vertex skin weights".into(),
            "morph targets / blendshapes".into(),
            "vertex normals".into(),
            "UV coordinates".into(),
            "embedded texture maps".into(),
            "animation curves".into(),
        ],
    };

    let source = SceneSource {
        path: Some(path.to_path_buf()),
        format: SourceFormat::Humanoit,
        sha256: source_sha256.to_string(),
        bytes: source_len,
        loaded_at_utc: now_utc(),
    };

    progress(LoadProgress::new(LoadPhase::Finalize, 85, "组装场景文档"));
    let doc = SceneDocument {
        schema_version: crate::model::SCENE_SCHEMA_VERSION,
        source,
        meshes,
        materials,
        skeleton: None,
        morph_targets: Vec::new(),
        animations: Vec::new(),
        attachments,
        contract,
    };
    Ok(doc)
}
