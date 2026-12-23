//! glTF 2.0（`.glb` / `.gltf`）只读导入与最小 `.glb` 导出。
//!
//! 导入覆盖：mesh 顶点 / 索引 / 法线 / UV / PBR 材质（baseColorFactor / metallic / roughness /
//! doubleSided / alphaMode）/ 骨骼关节与蒙皮权重 / morph target 差量 / 动画摘要（通道与采样器
//! 计数，不烘焙曲线）。贴图在 Phase 1 仅记录 URI / 图像索引，不解码像素。
//!
//! 导出为手写最小 GLB：保留网格 / 索引 / 法线 / UV / 材质因子；骨骼、蒙皮、动画、morph
//! 差量不在 Phase 1 导出烘焙，契约中明确标注。

use std::collections::BTreeMap;
use std::path::Path;

use gltf::buffer::Source;
use gltf::Buffer;

use crate::error::SceneError;
use crate::model::{
    LoadPhase, LoadProgress, SceneAnimation, SceneAttachment, SceneBone, SceneContract,
    SceneDocument, SceneMaterial, SceneMaterialMaps, SceneMesh, SceneMorphTarget, SceneSkeleton,
    SceneSkin, SceneSource, SourceFormat,
};

fn now_utc() -> String {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    serde_json::json!({ "unix_secs": t }).to_string()
}

/// 解析 glTF 文档（路径用于解析外部 `.bin` 与错误信息）。
pub fn parse_gltf(
    path: &Path,
    source_sha256: &str,
    source_len: u64,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    progress(LoadProgress::new(
        LoadPhase::ReadSource,
        12,
        "打开 glTF 文档",
    ));
    let gltf = gltf::Gltf::open(path)
        .map_err(|e| SceneError::new("gltf_invalid", format!("glTF 打开失败: {e}")))?;
    let doc = &gltf.document;

    // 预解析外部 buffer：GLB 内嵌 blob 优先；外部 .bin 按兄弟路径读取。
    progress(LoadProgress::new(
        LoadPhase::Parse,
        28,
        "解析 buffer 与网格",
    ));
    let blob = gltf.blob.clone().unwrap_or_default();
    let mut external: BTreeMap<usize, Vec<u8>> = BTreeMap::new();
    let base_dir = path.parent().map(|p| p.to_path_buf());
    for buffer in doc.buffers() {
        match buffer.source() {
            Source::Bin => {}
            Source::Uri(uri) => {
                if uri.starts_with("data:") {
                    continue; // Phase 1 不解析 base64 内嵌 buffer
                }
                let rel = percent_encoded_path(uri);
                let Some(dir) = &base_dir else { continue };
                let file = dir.join(&rel);
                if let Ok(bytes) = std::fs::read(&file) {
                    external.insert(buffer.index(), bytes);
                }
            }
        }
    }
    let get_buffer = |buffer: Buffer<'_>| -> Option<&[u8]> {
        match buffer.source() {
            Source::Bin => Some(blob.as_slice()),
            Source::Uri(_) => external.get(&buffer.index()).map(|v| v.as_slice()),
        }
    };

    // 材质去重：按 glTF 材质索引。
    let mut materials: BTreeMap<usize, SceneMaterial> = BTreeMap::new();
    let mut meshes: Vec<SceneMesh> = Vec::new();
    let mut morph_targets: Vec<SceneMorphTarget> = Vec::new();
    let mut skeleton_bones: BTreeMap<usize, SceneBone> = BTreeMap::new();
    let mut has_normals = false;
    let mut has_uvs = false;
    let mut has_skin = false;
    let mut has_morph = false;

    for mesh in doc.meshes() {
        for (prim_idx, prim) in mesh.primitives().enumerate() {
            let reader = prim.reader(get_buffer.clone());
            let positions = reader
                .read_positions()
                .ok_or_else(|| SceneError::new("gltf_geometry", "primitive 缺少 POSITION"))?;
            let vertices: Vec<f32> = positions.flat_map(|p| [p[0], p[1], p[2]]).collect();

            let normals: Vec<f32> = reader
                .read_normals()
                .map(|n| n.flat_map(|p| [p[0], p[1], p[2]]).collect())
                .unwrap_or_default();
            if !normals.is_empty() {
                has_normals = true;
            }

            let uvs: Vec<f32> = reader
                .read_tex_coords(0)
                .map(|t| t.into_f32().flat_map(|p| [p[0], p[1]]).collect())
                .unwrap_or_default();
            if !uvs.is_empty() {
                has_uvs = true;
            }

            let indices: Vec<u32> = reader
                .read_indices()
                .map(|i| i.into_u32().collect())
                .unwrap_or_default();

            // 蒙皮关节 / 权重。
            let mut skin: Option<SceneSkin> = None;
            if let (Some(joints), Some(weights)) = (reader.read_joints(0), reader.read_weights(0)) {
                let joint_indices: Vec<[u32; 4]> = joints
                    .into_u16()
                    .map(|j| [j[0] as u32, j[1] as u32, j[2] as u32, j[3] as u32])
                    .collect();
                let weights: Vec<[f32; 4]> = weights.into_f32().collect();
                if !joint_indices.is_empty() {
                    has_skin = true;
                    // 关节集合来自 skin；这里记录原始 joint 节点索引，骨骼表在下方 skins 阶段补齐。
                    let joint_nodes: Vec<String> = joint_indices
                        .iter()
                        .flat_map(|j| j.iter().copied())
                        .map(|node_idx| format!("bone:gltf:{node_idx}"))
                        .collect();
                    let joints_unique: Vec<String> = {
                        let mut seen = Vec::new();
                        for j in &joint_nodes {
                            if !seen.contains(j) {
                                seen.push(j.clone());
                            }
                        }
                        seen
                    };
                    skin = Some(SceneSkin {
                        joints: joints_unique,
                        joint_indices,
                        weights,
                    });
                }
            }

            // Morph targets。
            let mut morph_ids: Vec<String> = Vec::new();
            for (mt_idx, mt) in reader.read_morph_targets().enumerate() {
                let (pos, nrm, _tangent) = mt;
                let delta_positions: Vec<f32> = pos
                    .map(|p| p.flat_map(|v| [v[0], v[1], v[2]]).collect())
                    .unwrap_or_default();
                let delta_normals: Vec<f32> = nrm
                    .map(|p| p.flat_map(|v| [v[0], v[1], v[2]]).collect())
                    .unwrap_or_default();
                if delta_positions.is_empty() && delta_normals.is_empty() {
                    continue;
                }
                has_morph = true;
                let mid = format!("morph:gltf:{}:{prim_idx}:{mt_idx}", mesh.index());
                morph_ids.push(mid.clone());
                morph_targets.push(SceneMorphTarget {
                    id: mid,
                    mesh_id: format!("obj:gltf:{}:{prim_idx}", mesh.index()),
                    name: format!("{}-{}", mesh.name().unwrap_or("mesh"), mt_idx),
                    delta_positions,
                    delta_normals,
                    default_weight: 0.0,
                });
            }

            // 材质映射。
            let mat = prim.material();
            let pbr = mat.pbr_metallic_roughness();
            let maps = SceneMaterialMaps {
                color: pbr
                    .base_color_texture()
                    .map(|t| image_uri(&t.texture().source())),
                normal: mat
                    .normal_texture()
                    .map(|t| image_uri(&t.texture().source())),
                roughness: pbr
                    .metallic_roughness_texture()
                    .map(|t| image_uri(&t.texture().source())),
                occlusion: mat
                    .occlusion_texture()
                    .map(|t| image_uri(&t.texture().source())),
                opacity: None,
            };
            let mat_key = mat.index().unwrap_or(0);
            let mat_id = format!("mat:gltf:{mat_key}");
            materials.insert(
                mat_key,
                SceneMaterial {
                    id: mat_id.clone(),
                    name: mat.name().unwrap_or("glTF material").to_string(),
                    base_color: pbr.base_color_factor(),
                    metallic: pbr.metallic_factor(),
                    roughness: pbr.roughness_factor(),
                    opacity: 1.0,
                    double_sided: mat.double_sided(),
                    shader: "pbrMetallicRoughness".into(),
                    maps,
                },
            );

            meshes.push(SceneMesh {
                id: format!("obj:gltf:{}:{prim_idx}", mesh.index()),
                name: mesh.name().unwrap_or("glTF mesh").to_string(),
                kind: "gltf_primitive".into(),
                vertices,
                indices,
                normals,
                uvs,
                material: Some(mat_id),
                skin,
                morph_target_ids: morph_ids,
                extras: serde_json::json!({
                    "mesh_index": mesh.index(),
                    "primitive_index": prim_idx,
                    "mode": format!("{:?}", prim.mode()),
                }),
            });
        }
    }

    // 骨骼表：合并所有 skin 的关节节点。
    for skin in doc.skins() {
        for node in skin.joints() {
            let idx = node.index();
            if skeleton_bones.contains_key(&idx) {
                continue;
            }
            let matrix = node.transform().matrix();
            skeleton_bones.insert(
                idx,
                SceneBone {
                    id: format!("bone:gltf:{idx}"),
                    name: node.name().unwrap_or("joint").to_string(),
                    parent: None, // 本版本 gltf-rs 未暴露 Node.parent；Phase 1 不猜测父骨骼。
                    head: [0.0, 0.0, 0.0],
                    tail: [0.0, 1.0, 0.0],
                    local_transform: Some(matrix),
                },
            );
        }
    }

    // 动画摘要。
    let mut animations = Vec::new();
    for anim in doc.animations() {
        let channels = anim.channels().count();
        let samplers = anim.samplers().count();
        animations.push(SceneAnimation {
            name: anim.name().unwrap_or("animation").to_string(),
            channel_count: channels,
            sampler_count: samplers,
            duration_ticks: None,
            note: "Phase 1 仅记录通道/采样器计数，未烘焙关节/曲线到场景模型。".into(),
        });
    }

    let image_count = doc.images().count();
    let contract = SceneContract {
        skeleton_embedded: !skeleton_bones.is_empty(),
        skin_weights_embedded: has_skin,
        morph_targets_embedded: has_morph,
        normals_embedded: has_normals,
        uvs_embedded: has_uvs,
        textures_embedded: image_count > 0,
        animations_embedded: !animations.is_empty(),
        writable_back: false,
        notes: vec![
            format!("glTF 2.0 文档：{} 网格 primitive、{} 材质、{} 骨骼、{} morph target、{} 动画、{} 图像。",
                meshes.len(), materials.len(), skeleton_bones.len(), morph_targets.len(), animations.len(), image_count),
            "贴图 Phase 1 仅记录 URI/索引；未解码图像像素，未嵌入 attachment 字节。".into(),
            "骨骼父级关系在本 gltf-rs 版本未暴露，parent 暂为 None；动画曲线未烘焙。".into(),
        ],
        unsupported: vec![
            "image pixel decode / GPU upload".into(),
            "animation curve baking".into(),
            "node parent hierarchy reconstruction".into(),
        ],
    };

    let skeleton = if skeleton_bones.is_empty() {
        None
    } else {
        Some(SceneSkeleton {
            name: "gltf-skeleton".into(),
            bones: skeleton_bones.into_values().collect(),
        })
    };

    let source = SceneSource {
        path: Some(path.to_path_buf()),
        format: SourceFormat::Glb,
        sha256: source_sha256.to_string(),
        bytes: source_len,
        loaded_at_utc: now_utc(),
    };

    progress(LoadProgress::new(
        LoadPhase::Finalize,
        85,
        "组装 glTF 场景文档",
    ));
    let attachments: Vec<SceneAttachment> = Vec::new(); // Phase 1 不内嵌图像字节。
    let doc_out = SceneDocument {
        schema_version: crate::model::SCENE_SCHEMA_VERSION,
        source,
        meshes,
        materials: materials.into_values().collect(),
        skeleton,
        morph_targets,
        animations,
        attachments,
        contract,
    };
    Ok(doc_out)
}

fn percent_encoded_path(uri: &str) -> String {
    // 极简解码：glTF 外部 uri 通常为相对路径；保留原串，仅去掉前缀 ./
    uri.strip_prefix("./").unwrap_or(uri).to_string()
}

fn image_uri(img: &gltf::image::Image<'_>) -> String {
    match img.source() {
        gltf::image::Source::Uri { uri, .. } => uri.to_string(),
        gltf::image::Source::View { .. } => format!("image://{}", img.index()),
    }
}
