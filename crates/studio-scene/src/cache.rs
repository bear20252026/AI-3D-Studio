//! SHA-256 键控的 `.studio-cache` mmap 缓存。
//!
//! 缓存条目以**来源文件内容哈希**为键（不是路径）：同一份内容复制到别处仍命中；
//! 内容改动后哈希变化，旧条目自然失效。文件布局：
//!
//! ```text
//! magic[8] = b"SCENECACHE"
//! schema_version: u32 LE
//! format: u8            (SourceFormat 序号)
//! source_sha256: [u8; 32]
//! payload_len: u64 LE
//! payload_sha256: [u8; 32]
//! payload: payload_len   (SceneDocument JSON)
//! ```
//!
//! 读取时依次校验 magic / schema 版本 / 来源哈希 / 载荷哈希；任一不符即视为损坏并忽略。
//! 写入走临时文件 + `rename` 原子替换，避免半写状态被 mmap 读到。

use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use memmap2::Mmap;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use crate::error::SceneError;
use crate::model::{CacheOptions, SceneDocument, SourceFormat};

const MAGIC: &[u8; 8] = b"SCNCACHE";
const HEADER_LEN: usize = 8 + 4 + 1 + 32 + 8 + 32;

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn sha256_bytes(bytes: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().into()
}

fn cache_dir(opts: &CacheOptions) -> PathBuf {
    opts.cache_dir
        .clone()
        .unwrap_or_else(|| std::env::temp_dir().join("studio-scene-cache"))
}

fn cache_path(opts: &CacheOptions, source_sha256: &str) -> PathBuf {
    cache_dir(opts).join(format!("{source_sha256}.studio-cache"))
}

fn format_code(format: SourceFormat) -> u8 {
    match format {
        SourceFormat::Humanoit => 1,
        SourceFormat::Glb => 2,
        SourceFormat::Gltf => 3,
        SourceFormat::Usda => 4,
        SourceFormat::Usdc => 5,
        SourceFormat::Usdz => 6,
        SourceFormat::Blend => 7,
        SourceFormat::Unknown => 0,
    }
}

/// 尝试从缓存读取文档；未命中 / 损坏 / 版本不符时返回 `Ok(None)`。
pub fn lookup<T: DeserializeOwned>(
    opts: &CacheOptions,
    source_sha256: &str,
    format: SourceFormat,
    source_bytes: u64,
) -> Result<Option<T>, SceneError> {
    if !opts.enabled {
        return Ok(None);
    }
    if source_bytes > opts.max_source_bytes {
        return Ok(None);
    }
    let path = cache_path(opts, source_sha256);
    if !path.is_file() {
        return Ok(None);
    }
    let file = File::open(&path)
        .map_err(|e| SceneError::new("cache_io", format!("打开缓存失败 {path:?}: {e}")))?;
    let map = unsafe { Mmap::map(&file) }
        .map_err(|e| SceneError::new("cache_mmap", format!("mmap 缓存失败: {e}")))?;
    if map.len() < HEADER_LEN {
        return Ok(None);
    }
    if &map[0..8] != MAGIC {
        return Ok(None);
    }
    let schema = u32::from_le_bytes(map[8..12].try_into().unwrap());
    if schema != opts.schema_version {
        return Ok(None);
    }
    if map[12] != format_code(format) {
        return Ok(None);
    }
    let stored_hash: [u8; 32] = map[13..45].try_into().unwrap();
    if hex_encode(&stored_hash) != source_sha256 {
        return Ok(None);
    }
    let payload_len = u64::from_le_bytes(map[45..53].try_into().unwrap()) as usize;
    let payload_sha: [u8; 32] = map[53..85].try_into().unwrap();
    let payload_start = HEADER_LEN;
    let payload_end = payload_start
        .checked_add(payload_len)
        .ok_or_else(|| SceneError::new("cache_corrupt", "缓存载荷长度溢出"))?;
    if payload_end > map.len() {
        return Ok(None);
    }
    let payload = &map[payload_start..payload_end];
    if sha256_bytes(payload) != payload_sha {
        return Ok(None);
    }
    let doc: T = serde_json::from_slice(payload)
        .map_err(|e| SceneError::new("cache_decode", format!("缓存载荷反序列化失败: {e}")))?;
    Ok(Some(doc))
}

/// 原子写入缓存条目。
pub fn store(
    opts: &CacheOptions,
    source_sha256: &str,
    format: SourceFormat,
    doc: &SceneDocument,
) -> Result<(), SceneError> {
    if !opts.enabled {
        return Ok(());
    }
    let dir = cache_dir(opts);
    std::fs::create_dir_all(&dir)
        .map_err(|e| SceneError::new("cache_io", format!("创建缓存目录失败: {e}")))?;
    let payload =
        serde_json::to_vec(doc).map_err(|e| SceneError::new("cache_encode", e.to_string()))?;
    let payload_sha = sha256_bytes(&payload);
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&opts.schema_version.to_le_bytes());
    header.push(format_code(format));
    header.extend_from_slice(&hex_decode(source_sha256)?);
    header.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    header.extend_from_slice(&payload_sha);

    let path = dir.join(format!("{source_sha256}.studio-cache"));
    let tmp = dir.join(format!("{source_sha256}.tmp-{}", std::process::id()));
    {
        let mut f = File::create(&tmp)
            .map_err(|e| SceneError::new("cache_io", format!("创建临时缓存失败: {e}")))?;
        f.write_all(&header)
            .map_err(|e| SceneError::new("cache_io", e.to_string()))?;
        f.write_all(&payload)
            .map_err(|e| SceneError::new("cache_io", e.to_string()))?;
        f.sync_all()
            .map_err(|e| SceneError::new("cache_io", e.to_string()))?;
    }
    std::fs::rename(&tmp, &path)
        .map_err(|e| SceneError::new("cache_io", format!("替换缓存失败: {e}")))?;
    Ok(())
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(s: &str) -> Result<[u8; 32], SceneError> {
    if s.len() != 64 {
        return Err(SceneError::new("cache_key", "来源哈希必须为 64 位 hex"));
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).unwrap_or(""), 16)
            .map_err(|e| SceneError::new("cache_key", format!("非法 hex: {e}")))?;
    }
    Ok(out)
}

/// 读取来源文件字节并计算 SHA-256（只读，不写回原文件）。
pub fn read_source_file(path: &std::path::Path) -> Result<(Vec<u8>, String, u64), SceneError> {
    let bytes = std::fs::read(path)
        .map_err(|e| SceneError::new("io", format!("读取来源失败 {}: {e}", path.display())))?;
    let hash = sha256_hex(&bytes);
    let len = bytes.len() as u64;
    Ok((bytes, hash, len))
}
