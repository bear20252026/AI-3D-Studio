//! 最小手写 GLB 导出器（不依赖 gltf-rs 写出路径）。
//!
//! 保留：顶点位置、索引、法线、UV、PBR 材质因子与双面标记。
//! Phase 1 边界：蒙皮骨骼/权重、morph 差量、动画曲线、贴图像素不烘焙进 GLB；
//! 这些信息在返回文档的契约中已标注，导出 JSON 中不写对应扩展。

use std::path::Path;

use serde_json::json;

use crate::error::SceneError;
use crate::model::SceneDocument;

const GLB_MAGIC: u32 = 0x4654_6C67;
const GLB_VERSION: u32 = 2;
const CHUNK_JSON: u32 = 0x4E4F_534A;
const CHUNK_BIN: u32 = 0x004E_4942;

const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const UNSIGNED_INT: u32 = 5125;

#[derive(Default)]
struct BinBuilder {
    data: Vec<u8>,
    views: Vec<serde_json::Value>,
}

impl BinBuilder {
    fn align4(&mut self) {
        while !self.data.len().is_multiple_of(4) {
            self.data.push(0);
        }
    }

    fn push_view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.align4();
        let offset = self.data.len();
        self.data.extend_from_slice(bytes);
        let mut view = json!({ "buffer": 0, "byteOffset": offset, "byteLength": bytes.len() });
        if let Some(t) = target {
            view["target"] = json!(t);
        }
        self.views.push(view);
        self.views.len() - 1
    }

    fn push_f32s(&mut self, values: &[f32]) -> usize {
        let mut buf = Vec::with_capacity(values.len() * 4);
        for v in values {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        self.push_view(&buf, Some(34962)) // ARRAY_BUFFER
    }

    fn push_indices(&mut self, indices: &[u32]) -> Result<usize, SceneError> {
        let max = indices.iter().copied().max().unwrap_or(0);
        if max < 65536 {
            let mut buf = Vec::with_capacity(indices.len() * 2);
            for i in indices {
                buf.extend_from_slice(&(*i as u16).to_le_bytes());
            }
            Ok(self.push_view(&buf, Some(34963))) // ELEMENT_ARRAY_BUFFER
        } else {
            let mut buf = Vec::with_capacity(indices.len() * 4);
            for i in indices {
                buf.extend_from_slice(&i.to_le_bytes());
            }
            Ok(self.push_view(&buf, Some(34963)))
        }
    }
}

/// 将场景文档写为最小 `.glb`，返回写入字节数。
pub fn export_glb(doc: &SceneDocument, path: &Path) -> Result<u64, SceneError> {
    let mut bin = BinBuilder::default();
    let mut accessors: Vec<serde_json::Value> = Vec::new();
    let mut meshes_json: Vec<serde_json::Value> = Vec::new();
    let mut nodes_json: Vec<serde_json::Value> = Vec::new();

    for (mesh_idx, mesh) in doc.meshes.iter().enumerate() {
        if mesh.vertices.is_empty() {
            continue;
        }
        let vert_count = mesh.vertex_count();

        // POSITION
        let pos_view = bin.push_f32s(&mesh.vertices);
        let (min, max) = bounds(&mesh.vertices);
        let pos_accessor = accessors.len();
        accessors.push(json!({
            "bufferView": pos_view, "componentType": FLOAT, "count": vert_count,
            "type": "VEC3", "min": min, "max": max,
        }));

        let mut attributes = json!({ "POSITION": pos_accessor });

        // NORMAL
        if !mesh.normals.is_empty() && mesh.normals.len() == mesh.vertices.len() {
            let n_view = bin.push_f32s(&mesh.normals);
            let n_acc = accessors.len();
            accessors.push(json!({
                "bufferView": n_view, "componentType": FLOAT, "count": vert_count, "type": "VEC3",
            }));
            attributes["NORMAL"] = json!(n_acc);
        }

        // TEXCOORD_0
        if !mesh.uvs.is_empty() && mesh.uvs.len() == vert_count * 2 {
            let uv_view = bin.push_f32s(&mesh.uvs);
            let uv_acc = accessors.len();
            accessors.push(json!({
                "bufferView": uv_view, "componentType": FLOAT, "count": vert_count, "type": "VEC2",
            }));
            attributes["TEXCOORD_0"] = json!(uv_acc);
        }

        // INDICES
        let mut primitive = json!({ "attributes": attributes });
        if !mesh.indices.is_empty() {
            let idx_view = bin.push_indices(&mesh.indices)?;
            let idx_acc = accessors.len();
            let max = mesh.indices.iter().copied().max().unwrap_or(0);
            let component_type = if max < 65536 {
                UNSIGNED_SHORT
            } else {
                UNSIGNED_INT
            };
            accessors.push(json!({
                "bufferView": idx_view, "componentType": component_type,
                "count": mesh.indices.len(), "type": "SCALAR",
            }));
            primitive["indices"] = json!(idx_acc);
        }

        if let Some(mat_id) = &mesh.material {
            if let Some(mat_idx) = doc.materials.iter().position(|m| &m.id == mat_id) {
                primitive["material"] = json!(mat_idx);
            }
        }

        meshes_json.push(json!({ "name": mesh.name.clone(), "primitives": [primitive] }));
        nodes_json.push(json!({ "mesh": mesh_idx, "name": mesh.name.clone() }));
    }

    let materials_json: Vec<serde_json::Value> = doc
        .materials
        .iter()
        .map(|m| {
            json!({
                "name": m.name.clone(),
                "doubleSided": m.double_sided,
                "pbrMetallicRoughness": {
                    "baseColorFactor": m.base_color,
                    "metallicFactor": m.metallic,
                    "roughnessFactor": m.roughness,
                },
            })
        })
        .collect();

    bin.align4();
    let gltf_json = json!({
        "asset": { "version": "2.0", "generator": "studio-scene 0.1" },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes_json.len()).collect::<Vec<_>>() }],
        "nodes": nodes_json,
        "meshes": meshes_json,
        "materials": materials_json,
        "accessors": accessors,
        "bufferViews": bin.views,
        "buffers": [{ "byteLength": bin.data.len() }],
        "extras": {
            "note": "Phase 1 GLB export 不烘焙骨骼/蒙皮/动画/morph；贴图像素未嵌入。",
            "source": doc.source.format.as_str(),
        },
    });

    let json_bytes =
        serde_json::to_vec(&gltf_json).map_err(|e| SceneError::new("glb_encode", e.to_string()))?;
    let json_padded = pad_chunk(json_bytes, 0x20);
    let bin_padded = pad_chunk(bin.data, 0);

    let total = 12 + 8 + json_padded.len() + 8 + bin_padded.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&GLB_MAGIC.to_le_bytes());
    out.extend_from_slice(&GLB_VERSION.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json_padded.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_JSON.to_le_bytes());
    out.extend_from_slice(&json_padded);
    out.extend_from_slice(&(bin_padded.len() as u32).to_le_bytes());
    out.extend_from_slice(&CHUNK_BIN.to_le_bytes());
    out.extend_from_slice(&bin_padded);

    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| SceneError::new("io", e.to_string()))?;
        }
    }
    std::fs::write(path, &out).map_err(|e| SceneError::new("io", format!("写 GLB 失败: {e}")))?;
    Ok(out.len() as u64)
}

fn bounds(vertices: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for chunk in vertices.as_chunks::<3>().0 {
        for i in 0..3 {
            min[i] = min[i].min(chunk[i]);
            max[i] = max[i].max(chunk[i]);
        }
    }
    (min.to_vec(), max.to_vec())
}

fn pad_chunk(mut bytes: Vec<u8>, pad: u8) -> Vec<u8> {
    while !bytes.len().is_multiple_of(4) {
        bytes.push(pad);
    }
    bytes
}
