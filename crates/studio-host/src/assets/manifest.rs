//! 清单与 Epic 来源清单的类型解析。
//!
//! 语义对齐 `scripts/verify.py`：
//! - `distribution = "included"`：随仓库提供，在 `resources/` 下只读核对；
//! - `distribution = "companion"`：本机 Companion 转换结果，必需（`group = "character"`）；
//! - `distribution = "optional-not-installed"`：可选项，缺失不阻塞；
//! - `distribution = "local-export"`：本机历史导出，M1-03 不核对原件。
//!
//! `acceptedLegacy` 是上游明列的兼容摘要；文件字节 / 摘要命中主记录或兼容记录
//! 都视为已验证（兼容记录单独标注）。

use serde::Deserialize;
use std::path::Path;

use super::digest::sha256_file;
use super::error::AssetError;

/// 一条兼容版本记录（`acceptedLegacy`）。
#[derive(Debug, Clone, Deserialize)]
pub struct LegacyRecord {
    pub bytes: u64,
    pub sha256: String,
}

/// 清单中的单个资源条目。
#[derive(Debug, Clone, Deserialize)]
pub struct ManifestEntry {
    pub group: String,
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
    pub distribution: String,
    #[serde(default)]
    pub publisher: Option<String>,
    #[serde(default)]
    pub version: Option<u64>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub notice: Option<String>,
    #[serde(default, rename = "acceptedLegacy")]
    pub legacy: Option<LegacyRecord>,
    #[serde(default, rename = "verifiedLocalSha256")]
    pub verified_local_sha256: Option<String>,
}

impl ManifestEntry {
    /// 该条目是否为必需（Companion 角色基础数据）。
    pub fn is_required(&self) -> bool {
        self.distribution == "companion" && self.group == "character"
    }

    /// 该条目是否为可选项（未安装不阻塞）。
    pub fn is_optional(&self) -> bool {
        self.distribution == "optional-not-installed"
    }

    /// 该条目是否为本机历史导出（不随发布核对）。
    pub fn is_local_export(&self) -> bool {
        self.distribution == "local-export"
    }

    /// 主记录 + 兼容记录构成的允许集合 `(bytes, sha256)`。
    pub fn allowed_records(&self) -> Vec<(u64, String)> {
        let mut records = vec![(self.bytes, self.sha256.clone())];
        if let Some(legacy) = &self.legacy {
            records.push((legacy.bytes, legacy.sha256.clone()));
        }
        records
    }
}

/// `resources/manifest.json`。
#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    #[serde(default)]
    pub humanoit: String,
    #[serde(default)]
    pub threadfit: String,
    pub files: Vec<ManifestEntry>,
}

impl Manifest {
    /// 从 `resources/` 目录读取清单。
    pub fn read(resources_dir: &Path) -> Result<Self, AssetError> {
        let path = resources_dir.join("manifest.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| AssetError::MissingInput(format!("manifest.json: {e}")))?;
        serde_json::from_str(&text).map_err(|e| AssetError::ManifestParse(e.to_string()))
    }

    /// 按分组过滤条目。
    pub fn by_group(&self, group: &str) -> Vec<&ManifestEntry> {
        self.files.iter().filter(|e| e.group == group).collect()
    }

    /// 按分发方式过滤条目。
    pub fn by_distribution(&self, distribution: &str) -> Vec<&ManifestEntry> {
        self.files
            .iter()
            .filter(|e| e.distribution == distribution)
            .collect()
    }
}

/// Epic 来源清单 `resources/epic-sources.json` 的关键字段。
#[derive(Debug, Clone, Deserialize)]
pub struct EpicSources {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub publisher: String,
    #[serde(default)]
    pub engine_version: String,
    #[serde(default)]
    pub revision: String,
    #[serde(default)]
    pub source_manifest: Option<String>,
    pub terms: EpicTerms,
    pub policy: EpicPolicy,
    #[serde(default)]
    pub totals: EpicTotals,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EpicTerms {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct EpicPolicy {
    #[serde(default)]
    pub explicit_user_consent_required: bool,
    #[serde(default)]
    pub allow_network_before_consent: bool,
    #[serde(default)]
    pub allow_redirects: bool,
    #[serde(default)]
    pub allow_arbitrary_urls: bool,
    #[serde(default)]
    pub bundle_raw_files: bool,
    #[serde(default)]
    pub reuse_verified_files: bool,
    #[serde(default)]
    pub preferred_installer: Option<String>,
    #[serde(default)]
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct EpicTotals {
    #[serde(default)]
    pub archives: u32,
    #[serde(default)]
    pub compressed_bytes: u64,
    #[serde(default)]
    pub inputs: u32,
    #[serde(default)]
    pub input_bytes: u64,
    #[serde(default)]
    pub standard_outputs: u32,
    #[serde(default)]
    pub standard_output_bytes: u64,
}

impl EpicSources {
    /// 读取 Epic 来源清单。
    pub fn read(resources_dir: &Path) -> Result<Self, AssetError> {
        let path = resources_dir.join("epic-sources.json");
        let text = std::fs::read_to_string(&path)
            .map_err(|e| AssetError::MissingInput(format!("epic-sources.json: {e}")))?;
        serde_json::from_str(&text).map_err(|e| AssetError::ManifestParse(e.to_string()))
    }

    /// 校验条款文件摘要是否与清单记录一致；摘要缺失时返回 `None`。
    pub fn verify_terms_digest(&self, notices_dir: &Path) -> Result<Option<bool>, AssetError> {
        let Some(expected) = &self.terms.sha256 else {
            return Ok(None);
        };
        let path = notices_dir.join(&self.terms.path);
        if !path.is_file() {
            return Ok(Some(false));
        }
        let actual = sha256_file(&path)?;
        Ok(Some(actual == *expected))
    }
}
