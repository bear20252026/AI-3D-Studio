//! OpenUSD（`.usda` / `.usdc` / `.usdz`）只读导入。
//!
//! 默认通过纯 Rust MIT 依赖 [`openusd`](https://github.com/mxpv/openusd)（crates.io `openusd` 0.9）
//! 打开 Stage，复用其图层合成（subLayers / references / payloads）能力；遍历 `Mesh` prim，
//! 读取 `points` / `faceVertexIndices` / `normals` / `primvars:st`。
//!
//! Phase 1 边界：
//! - 不做 n-gon 三角化（`faceVertexCounts` 未参与展开）；
//! - 不读取 UsdSkel 骨架 / 蒙皮权重、不读取材质贴图与动画曲线；
//! - 关闭 `usd-openusd` feature 时返回明确的未启用错误，不静默降级。

use std::path::Path;

use crate::error::SceneError;
use crate::model::{LoadPhase, LoadProgress, SceneDocument};
#[cfg(feature = "usd-openusd")]
use crate::model::{SceneContract, SceneMesh, SceneSource, SourceFormat};

#[cfg(feature = "usd-openusd")]
pub fn parse_usd(
    path: &Path,
    source_sha256: &str,
    source_len: u64,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    use openusd::usd;

    let format = SourceFormat::from_path(path);
    progress(LoadProgress::new(
        LoadPhase::ReadSource,
        12,
        "读取 USD 来源",
    ));

    progress(LoadProgress::new(
        LoadPhase::Parse,
        35,
        "打开 USD Stage 并合成图层",
    ));
    let stage = usd::Stage::open(&path.to_string_lossy())
        .map_err(|e| SceneError::new("usd_invalid", format!("USD Stage 打开失败: {e}")))?;
    let compose_warnings: Vec<String> = stage
        .composition_errors()
        .iter()
        .map(|e| format!("{e}"))
        .collect();

    progress(LoadProgress::new(
        LoadPhase::BuildMeshes,
        55,
        "遍历 Mesh prim",
    ));
    let mut meshes: Vec<SceneMesh> = Vec::new();
    let mut has_normals = false;
    let mut has_uvs = false;

    for root in stage
        .root_prims()
        .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
    {
        let abs_path = format!("/{}", root.as_str());
        let prim = stage
            .prim(&abs_path)
            .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?;
        walk_prim(&prim, &mut meshes, &mut has_normals, &mut has_uvs)?;
    }

    let contract = SceneContract {
        skeleton_embedded: false,
        skin_weights_embedded: false,
        morph_targets_embedded: false,
        normals_embedded: has_normals,
        uvs_embedded: has_uvs,
        textures_embedded: false,
        animations_embedded: false,
        writable_back: false,
        notes: {
            let mut notes = vec![
                format!("OpenUSD Stage：{} 个 Mesh prim。", meshes.len()),
                "通过 openusd 纯 Rust 解析器合成 subLayer/reference/payload 图层。".into(),
                "Phase 1 未读取 UsdSkel 骨架/蒙皮、材质贴图与动画曲线；n-gon 未三角化。".into(),
            ];
            if !compose_warnings.is_empty() {
                notes.push(format!(
                    "图层合成告警 {} 条：{}",
                    compose_warnings.len(),
                    compose_warnings.join("; ")
                ));
            }
            notes
        },
        unsupported: vec![
            "UsdSkel skeleton / skin weights".into(),
            "n-gon triangulation".into(),
            "material texture resolution".into(),
            "animation clips".into(),
        ],
    };

    let source = SceneSource {
        path: Some(path.to_path_buf()),
        format,
        sha256: source_sha256.to_string(),
        bytes: source_len,
        loaded_at_utc: crate::humanoit::now_utc(),
    };
    let doc = SceneDocument {
        schema_version: crate::model::SCENE_SCHEMA_VERSION,
        source,
        meshes,
        materials: Vec::new(),
        skeleton: None,
        morph_targets: Vec::new(),
        animations: Vec::new(),
        attachments: Vec::new(),
        contract,
    };
    progress(LoadProgress::new(
        LoadPhase::Finalize,
        85,
        "组装 USD 场景文档",
    ));
    Ok(doc)
}

#[cfg(feature = "usd-openusd")]
fn walk_prim(
    prim: &openusd::usd::Prim,
    meshes: &mut Vec<SceneMesh>,
    has_normals: &mut bool,
    has_uvs: &mut bool,
) -> Result<(), SceneError> {
    let type_name = prim
        .type_name()
        .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
        .map(|t| t.as_str().to_string())
        .unwrap_or_default();
    if type_name == "Mesh" {
        let path = prim.path().to_string();
        let points = prim
            .attribute("points")
            .get::<Vec<[f32; 3]>>()
            .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
            .unwrap_or_default();
        let indices: Vec<u32> = prim
            .attribute("faceVertexIndices")
            .get::<Vec<i32>>()
            .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
            .unwrap_or_default()
            .into_iter()
            .map(|i| i.max(0) as u32)
            .collect();
        let normals: Vec<f32> = prim
            .attribute("normals")
            .get::<Vec<[f32; 3]>>()
            .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
            .unwrap_or_default()
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let uvs: Vec<f32> = prim
            .attribute("primvars:st")
            .get::<Vec<[f32; 2]>>()
            .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
            .unwrap_or_default()
            .iter()
            .flat_map(|p| [p[0], p[1]])
            .collect();
        if !normals.is_empty() {
            *has_normals = true;
        }
        if !uvs.is_empty() {
            *has_uvs = true;
        }
        if !points.is_empty() {
            meshes.push(SceneMesh {
                id: format!("obj:usd:{path}"),
                name: path.clone(),
                kind: "usd_mesh".into(),
                vertices: points.iter().flat_map(|p| [p[0], p[1], p[2]]).collect(),
                indices,
                normals,
                uvs,
                material: None,
                skin: None,
                morph_target_ids: Vec::new(),
                extras: serde_json::json!({ "prim_path": path }),
            });
        }
    }
    for child in prim
        .children()
        .map_err(|e| SceneError::new("usd_invalid", e.to_string()))?
    {
        walk_prim(&child, meshes, has_normals, has_uvs)?;
    }
    Ok(())
}

#[cfg(not(feature = "usd-openusd"))]
pub fn parse_usd(
    _path: &Path,
    _source_sha256: &str,
    _source_len: u64,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    progress(LoadProgress::new(LoadPhase::Done, 100, "USD 支持未启用"));
    Err(SceneError::new(
        "usd_disabled",
        "本构建未启用 `usd-openusd` feature：OpenUSD 解析依赖未编译进来。",
    ))
}
