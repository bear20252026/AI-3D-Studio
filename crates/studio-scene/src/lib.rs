//! Issue #13 Phase 1 原生快速场景加载器（`studio-scene`）。
//!
//! # 支持格式
//!
//! | 格式 | 导入 | 导出 | 说明 |
//! |---|---|---|---|
//! | `.humanoit` | 只读 | — | 复用 `studio-project` 归档校验；映射衣柜部件网格与 PBR 材质 |
//! | `.glb` / `.gltf` | 只读 | `.glb` | glTF 2.0；网格/法线/UV/PBR/骨骼/蒙皮/morph/动画摘要 |
//! | `.usda` / `.usdc` / `.usdz` | 只读 | — | 纯 Rust `openusd` 合成图层并遍历 Mesh prim |
//! | `.blend` | 经 Blender 无头桥接 | — | 可选外部进程；未装 Blender 时返回明确错误 |
//!
//! # 可复用 API
//!
//! - [`SceneDocument`] / [`SceneMesh`] / [`SceneMaterial`] / [`SceneSkeleton`] / [`SceneSkin`]
//!   / [`SceneMorphTarget`] / [`SceneAnimation`] / [`SceneAttachment`] / [`SceneContract`]
//! - [`load_humanoit`] / [`load_glb`] / [`load_usd`] / [`load_auto`]
//! - [`CacheOptions`] / [`LoadProgress`] / [`LoadPhase`]
//! - [`export_glb`] / [`blend::convert_blend_to_glb`]
//!
//! core 为跨平台纯 Rust：不出现平台特定 `cfg`，不启动浏览器 / worker 进程；
//! 唯一的子进程调用是可选的 Blender 无头桥接。

pub mod blend;
pub mod cache;
pub mod error;
pub mod glb_export;
pub mod gltf;
pub mod humanoit;
pub mod model;
pub mod usd;

pub use blend::find_blender;
pub use error::SceneError;
pub use glb_export::export_glb;
pub use model::CacheOptions;
pub use model::{
    LoadPhase, LoadProgress, SceneAnimation, SceneAttachment, SceneBone, SceneContract,
    SceneDocument, SceneMaterial, SceneMaterialMaps, SceneMesh, SceneMorphTarget, SceneSkeleton,
    SceneSkin, SceneSource, SourceFormat, SCENE_SCHEMA_VERSION,
};

use std::path::Path;

/// 通用缓存包装：先按来源内容哈希查缓存，未命中则调用解析闭包并原子写回。
fn cached<F>(
    path: &Path,
    opts: &CacheOptions,
    progress: &mut dyn FnMut(LoadProgress),
    format: SourceFormat,
    parse: F,
) -> Result<SceneDocument, SceneError>
where
    F: Fn(&Path, &str, u64, &mut dyn FnMut(LoadProgress)) -> Result<SceneDocument, SceneError>,
{
    let (_bytes, source_sha256, source_len) = cache::read_source_file(path)?;

    progress(LoadProgress::new(LoadPhase::CacheLookup, 8, "查询场景缓存"));
    if let Some(doc) = cache::lookup::<SceneDocument>(opts, &source_sha256, format, source_len)? {
        progress(LoadProgress::new(LoadPhase::Done, 100, "缓存命中"));
        return Ok(doc);
    }

    let doc = parse(path, &source_sha256, source_len, progress)?;

    progress(LoadProgress::new(LoadPhase::CacheStore, 92, "写入场景缓存"));
    cache::store(opts, &source_sha256, format, &doc)?;
    progress(LoadProgress::new(LoadPhase::Done, 100, "加载完成"));
    Ok(doc)
}

/// 只读加载 `.humanoit` 归档。
pub fn load_humanoit(
    path: &Path,
    opts: &CacheOptions,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    cached(
        path,
        opts,
        progress,
        SourceFormat::Humanoit,
        humanoit::parse_humanoit,
    )
}

/// 只读加载 glTF 2.0（`.glb` / `.gltf`）。
pub fn load_glb(
    path: &Path,
    opts: &CacheOptions,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    let format = SourceFormat::from_path(path);
    cached(path, opts, progress, format, gltf::parse_gltf)
}

/// 只读加载 OpenUSD（`.usda` / `.usdc` / `.usdz`）。
pub fn load_usd(
    path: &Path,
    opts: &CacheOptions,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    let format = SourceFormat::from_path(path);
    cached(path, opts, progress, format, usd::parse_usd)
}

/// 按扩展名自动分派加载；`.blend` 不直接读取，需先走 Blender 桥接导出 GLB。
pub fn load_auto(
    path: &Path,
    opts: &CacheOptions,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<SceneDocument, SceneError> {
    match SourceFormat::from_path(path) {
        SourceFormat::Humanoit => load_humanoit(path, opts, progress),
        SourceFormat::Glb | SourceFormat::Gltf => load_glb(path, opts, progress),
        SourceFormat::Usda | SourceFormat::Usdc | SourceFormat::Usdz => load_usd(path, opts, progress),
        SourceFormat::Blend => Err(SceneError::new(
            "blend_unsupported",
            ".blend 为 Blender 私有格式；请先通过 `studio_scene::blend::convert_blend_to_glb` 无头导出为 .glb 后再加载。",
        )),
        SourceFormat::Unknown => Err(SceneError::new(
            "format_unknown",
            format!("无法识别的场景格式: {}", path.display()),
        )),
    }
}

#[cfg(test)]
mod tests;
