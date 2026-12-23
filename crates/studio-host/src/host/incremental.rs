//! M2 增量复用：工程摘要缓存与失效规则。
//!
//! 打开工程时先比较文件长度与修改时间；一致则复用上次 SHA-256 与摘要，避免
//! 重复读取 / 哈希大工程。任一元数据变化即失效并重新计算（命中 / 失效次数进入指标）。

use std::collections::HashMap;
use std::path::Path;
use std::time::UNIX_EPOCH;

use studio_protocol::ProjectDigest;

/// 缓存的一条工程摘要。
#[derive(Debug, Clone)]
pub struct CachedDigest {
    pub len: u64,
    pub modified_ns: u128,
    pub digest: ProjectDigest,
}

/// 工程摘要缓存。
#[derive(Debug, Default)]
pub struct DigestCache {
    entries: HashMap<String, CachedDigest>,
}

/// 文件元数据键：长度 + 修改时间（纳秒）。
pub fn file_key(meta: &std::fs::Metadata) -> (u64, u128) {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    (meta.len(), modified)
}

impl DigestCache {
    pub fn get_fresh(&self, path: &str, len: u64, modified_ns: u128) -> Option<ProjectDigest> {
        self.entries
            .get(path)
            .and_then(|c| (c.len == len && c.modified_ns == modified_ns).then(|| c.digest.clone()))
    }

    /// 返回是否存在旧条目（用于判断是否为失效而非常次未命中）。
    pub fn contains(&self, path: &str) -> bool {
        self.entries.contains_key(path)
    }

    pub fn insert(&mut self, path: &str, len: u64, modified_ns: u128, digest: ProjectDigest) {
        self.entries.insert(
            path.to_string(),
            CachedDigest {
                len,
                modified_ns,
                digest,
            },
        );
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }
}

/// 读取文件元数据键；文件不存在时返回 InvalidArgument 风格消息。
pub fn key_for_path(path: &Path) -> Result<(u64, u128), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("工程文件不存在或不可读: {e}"))?;
    Ok(file_key(&meta))
}
