//! 只读资源检查：清单核对、条款摘要、确认状态与结果分类。
//!
//! 本阶段**只读文件状态**：不下载、不挂载、不展示预览、不自动应用预设。
//! 核对语义对齐 `scripts/verify.py`：主记录与 `acceptedLegacy` 兼容记录均视为
//! 已验证；必需项缺失 / 损坏进入 `missing_assets`，未确认项进入 `consent_required`。

use std::path::{Path, PathBuf};

use studio_protocol::{AssetRequirement, ConsentRequirement, ErrorCode};

use super::config::AssetConfig;
use super::consent::{ConsentSpec, ConsentStore, RecordState};
use super::digest::{sha256_file, sha256_hex};
use super::error::AssetError;
use super::manifest::{EpicSources, Manifest, ManifestEntry};

/// 单个资源条目的核对状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetState {
    /// 与主记录一致。
    Verified,
    /// 命中兼容记录（acceptedLegacy）。
    VerifiedLegacy,
    /// 必需 / 随附条目缺失。
    Missing,
    /// 文件存在但大小或摘要不符。
    Corrupted,
    /// 可选项缺失（不阻塞）。
    OptionalMissing,
    /// 本机历史导出，M1-03 不核对原件。
    LocalExport,
    /// 资源根目录不可解析（开发 / 安装位置未知）。
    LocationUnknown,
}

impl AssetState {
    /// 是否为阻塞性异常（缺失 / 损坏 / 位置未知）。
    pub fn blocking(&self) -> bool {
        matches!(
            self,
            AssetState::Missing | AssetState::Corrupted | AssetState::LocationUnknown
        )
    }
}

/// 单个资源条目的核对结果。
#[derive(Debug, Clone)]
pub struct AssetStatus {
    /// 关联确认项 ID（Companion 包为 `epic-metahuman`；随附项为 manifest 分组）。
    pub consent_id: String,
    /// 资源稳定标识（条目级，便于精确定位）。
    pub id: String,
    /// 资源类别：`package` / `face` / `hair` / `runtime` / `bundle`。
    pub kind: String,
    /// 展示标题。
    pub title: String,
    /// manifest 分组。
    pub group: String,
    /// 清单相对路径。
    pub path: String,
    /// 是否必需。
    pub required: bool,
    /// 核对状态。
    pub state: AssetState,
    /// 期望字节数（主记录）。
    pub expected_bytes: u64,
    /// 期望 SHA-256（主记录）。
    pub expected_sha256: String,
    /// 本机实际字节数（如发现）。
    pub actual_bytes: Option<u64>,
    /// 本机实际 SHA-256（如可读）。
    pub actual_sha256: Option<String>,
    /// 补充说明（脱敏后）。
    pub detail: Option<String>,
}

/// 一项确认资源的汇总状态（供 08 首次启动页 / 设置页展示）。
#[derive(Debug, Clone)]
pub struct ConsentStatus {
    pub id: String,
    pub title: String,
    pub publisher: String,
    pub purpose: String,
    pub version: String,
    pub source: String,
    /// 条款相对路径（可离线阅读）。
    pub notice: String,
    /// 条款文件 SHA-256 摘要。
    pub terms_digest: String,
    /// 条款摘要与来源清单记录是否一致（仅 Epic 可核对；其余为 None）。
    pub terms_match: Option<bool>,
    pub required: bool,
    /// 本机记录有效性。
    pub local_state: RecordState,
    /// 是否存在有效接受记录（条款摘要一致）。
    pub confirmed: bool,
    /// 本次请求入参是否携带该 ID（仅用于核对，不构成确认）。
    pub requested: bool,
    /// 绑定的资源条目核对结果。
    pub bound_assets: Vec<AssetStatus>,
}

/// 检查结果汇总计数。
#[derive(Debug, Clone, Default)]
pub struct CheckTotals {
    pub verified: u32,
    pub verified_legacy: u32,
    pub missing_required: u32,
    pub corrupted: u32,
    pub optional_missing: u32,
    pub local_exports: u32,
}

/// 检查结论：可直接映射为协议成功 / 错误体。
#[derive(Debug, Clone)]
pub enum CheckOutcome {
    /// 确认与资源均满足。
    Ready,
    /// 存在待确认项（资源诊断另见报告）。
    ConsentRequired { required: Vec<ConsentRequirement> },
    /// 存在缺失 / 损坏的必需资源。
    MissingAssets { missing: Vec<AssetRequirement> },
    /// 同时缺少确认与资源。
    Blocked {
        required: Vec<ConsentRequirement>,
        missing: Vec<AssetRequirement>,
    },
}

/// 只读检查报告。
#[derive(Debug, Clone)]
pub struct CheckReport {
    pub consents: Vec<ConsentStatus>,
    pub assets: Vec<AssetStatus>,
    pub outcome: CheckOutcome,
    pub totals: CheckTotals,
}

/// 执行只读检查。
///
/// `accepted_consents` 仅记录调用方在本次请求中声明的 ID；**不会**因为入参出现
/// 某 ID 就视为已确认——有效确认必须来自本机人工入口写入的记录。
pub fn check(
    config: &AssetConfig,
    accepted_consents: &[String],
    store: &ConsentStore,
) -> Result<CheckReport, AssetError> {
    let resources_dir = config.resources_dir();
    let notices_dir = config.notices_dir();

    let manifest = match &resources_dir {
        Some(dir) => Manifest::read(dir)?,
        None => {
            return Err(AssetError::MissingInput(
                "无法解析仓库 resources 目录".into(),
            ))
        }
    };
    let epic = EpicSources::read(&resources_dir.clone().unwrap())?;

    // 条款摘要：逐项读取 notices 文件。
    let mut terms: Vec<(ConsentSpec, String, Option<bool>)> = Vec::new();
    for spec in super::consent::catalog() {
        let (digest, terms_match) = match &notices_dir {
            Some(dir) => {
                let path = dir.join(spec.notice_rel);
                if path.is_file() {
                    let bytes = std::fs::read(&path)?;
                    (sha256_hex(&bytes), None)
                } else {
                    ("unavailable".to_string(), Some(false))
                }
            }
            None => ("unavailable".to_string(), Some(false)),
        };
        // Epic 条款额外与 epic-sources.json 记录摘要交叉核对。
        let terms_match = if spec.id == "epic-metahuman" {
            let notice_root: &Path = notices_dir.as_deref().unwrap_or(Path::new("."));
            epic.verify_terms_digest(notice_root)?
        } else {
            terms_match
        };
        terms.push((spec.clone(), digest, terms_match));
    }

    // 逐条目核对。
    let mut assets: Vec<AssetStatus> = Vec::new();
    for entry in &manifest.files {
        assets.push(check_entry(config, &manifest, &epic, entry)?);
    }

    // 按确认项绑定条目。
    let mut consents: Vec<ConsentStatus> = Vec::new();
    for (spec, digest, terms_match) in &terms {
        let bound: Vec<AssetStatus> = assets.iter().filter(|a| binds(a, &spec)).cloned().collect();
        let state = store.state_for(spec.id, digest);
        let confirmed = state == RecordState::Accepted;
        let requested = accepted_consents.iter().any(|id| id == spec.id);
        consents.push(ConsentStatus {
            id: spec.id.to_string(),
            title: spec.title.to_string(),
            publisher: spec.publisher.to_string(),
            purpose: spec.purpose.to_string(),
            version: spec.version.to_string(),
            source: spec.source.to_string(),
            notice: spec.notice_rel.to_string(),
            terms_digest: digest.clone(),
            terms_match: *terms_match,
            required: spec.required,
            local_state: state,
            confirmed,
            requested,
            bound_assets: bound,
        });
    }

    // 未绑定到确认项的随附条目（anatomy / porcelain / mediapipe 等）保留在报告中。
    let mut totals = CheckTotals::default();
    for asset in &assets {
        match asset.state {
            AssetState::Verified => totals.verified += 1,
            AssetState::VerifiedLegacy => totals.verified_legacy += 1,
            AssetState::Missing => totals.missing_required += 1,
            AssetState::Corrupted => totals.corrupted += 1,
            AssetState::OptionalMissing => totals.optional_missing += 1,
            AssetState::LocalExport => totals.local_exports += 1,
            AssetState::LocationUnknown => totals.missing_required += 1,
        }
    }

    let required_consents: Vec<ConsentRequirement> = consents
        .iter()
        .filter(|c| !c.confirmed)
        .map(|c| ConsentRequirement {
            id: c.id.clone(),
            title: c.title.clone(),
            notice: c.purpose.clone(),
            source: Some(c.publisher.clone()),
        })
        .collect();

    let missing: Vec<AssetRequirement> = assets
        .iter()
        .filter(|a| a.required && a.state.blocking())
        .map(|a| a.to_requirement())
        .collect();

    let outcome = match (required_consents.is_empty(), missing.is_empty()) {
        (true, true) => CheckOutcome::Ready,
        (false, true) => CheckOutcome::ConsentRequired {
            required: required_consents,
        },
        (true, false) => CheckOutcome::MissingAssets { missing },
        (false, false) => CheckOutcome::Blocked {
            required: required_consents,
            missing,
        },
    };

    Ok(CheckReport {
        consents,
        assets,
        outcome,
        totals,
    })
}

fn binds(asset: &AssetStatus, spec: &ConsentSpec) -> bool {
    if spec.groups.contains(&asset.group.as_str()) {
        return true;
    }
    match spec.distribution {
        Some(dist) => dist == "companion" && asset.group == "character",
        None => false,
    }
}

/// 核对单条清单条目。
fn check_entry(
    config: &AssetConfig,
    _manifest: &Manifest,
    _epic: &EpicSources,
    entry: &ManifestEntry,
) -> Result<AssetStatus, AssetError> {
    let consent_id = consent_id_for(entry);
    let kind = kind_for(entry);
    let title = title_for(entry);

    if entry.is_local_export() {
        return Ok(AssetStatus {
            consent_id,
            id: entry.path.clone(),
            kind: kind.to_string(),
            title,
            group: entry.group.clone(),
            path: entry.path.clone(),
            required: false,
            state: AssetState::LocalExport,
            expected_bytes: entry.bytes,
            expected_sha256: entry.sha256.clone(),
            actual_bytes: None,
            actual_sha256: None,
            detail: Some("本机历史导出，M1-03 不核对原件".into()),
        });
    }

    let located: Option<PathBuf> = match entry.distribution.as_str() {
        "included" => config
            .resources_dir()
            .map(|root| root.join(&entry.path))
            .filter(|p| p.is_file()),
        "companion" => find_companion(config, &entry.path, &entry.sha256),
        "optional-not-installed" => find_companion(config, &entry.path, &entry.sha256),
        _ => None,
    };

    let Some(path) = located else {
        let state = if entry.is_optional() {
            AssetState::OptionalMissing
        } else if config.resources_dir().is_none() || config.package_candidates().is_empty() {
            AssetState::LocationUnknown
        } else {
            AssetState::Missing
        };
        return Ok(AssetStatus {
            consent_id,
            id: entry.path.clone(),
            kind: kind.to_string(),
            title,
            group: entry.group.clone(),
            path: entry.path.clone(),
            required: entry.is_required(),
            state,
            expected_bytes: entry.bytes,
            expected_sha256: entry.sha256.clone(),
            actual_bytes: None,
            actual_sha256: None,
            detail: Some(detail_missing(entry, config)),
        });
    };

    let actual_bytes = path.metadata().map(|m| m.len()).ok();
    let actual_sha256 = sha256_file(&path).ok();
    let allowed = entry.allowed_records();
    let matches_primary = actual_bytes == Some(entry.bytes)
        && actual_sha256.as_deref() == Some(entry.sha256.as_str());
    let matches_legacy = allowed
        .iter()
        .skip(1)
        .any(|(b, s)| actual_bytes == Some(*b) && actual_sha256.as_deref() == Some(s.as_str()));

    let state = if matches_primary {
        AssetState::Verified
    } else if matches_legacy {
        AssetState::VerifiedLegacy
    } else {
        AssetState::Corrupted
    };

    Ok(AssetStatus {
        consent_id,
        id: entry.path.clone(),
        kind: kind.to_string(),
        title,
        group: entry.group.clone(),
        path: entry.path.clone(),
        required: entry.is_required(),
        state,
        expected_bytes: entry.bytes,
        expected_sha256: entry.sha256.clone(),
        actual_bytes,
        actual_sha256,
        detail: None,
    })
}

fn consent_id_for(entry: &ManifestEntry) -> String {
    match entry.group.as_str() {
        "sora-05" => "sora-05-face".to_string(),
        "shadow-blonde" => "shadow-blonde-hair".to_string(),
        "character" => "epic-metahuman".to_string(),
        other => other.to_string(),
    }
}

fn kind_for(entry: &ManifestEntry) -> &'static str {
    match entry.group.as_str() {
        "sora-05" => "face",
        "shadow-blonde" => "hair",
        "character" => "runtime",
        "skin" | "athletic" => "bundle",
        _ => "asset",
    }
}

fn title_for(entry: &ManifestEntry) -> String {
    match entry.group.as_str() {
        "sora-05" => "Humanoit · Sora 05 脸型".to_string(),
        "shadow-blonde" => "Humanoit · Shadow Blonde 发型".to_string(),
        "character" => format!("Epic MetaHuman · {}", entry.path),
        other => format!("{other} · {}", entry.path),
    }
}

fn detail_missing(entry: &ManifestEntry, _config: &AssetConfig) -> String {
    if entry.is_optional() {
        "可选项未安装，不阻塞运行".to_string()
    } else {
        format!(
            "未在默认 Companion 目录或显式配置目录发现；期望 {} 字节 / {}",
            entry.bytes,
            &entry.sha256[..12]
        )
    }
}

/// 在候选 Companion 根目录中定位条目（对齐 verify.py 的候选规则）。
fn find_companion(config: &AssetConfig, rel: &str, sha: &str) -> Option<PathBuf> {
    for root in config.package_candidates() {
        let direct = root.join(rel);
        if direct.is_file() {
            return Some(direct);
        }
        // character-5.9/<variant>/<rel>
        let variant_dir = root.join("character-5.9");
        if let Ok(entries) = std::fs::read_dir(&variant_dir) {
            for entry in entries.flatten() {
                let candidate = entry.path().join(rel);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        // Library/**/<sha256>
        if let Some(found) = walk_library(&root.join("Library"), sha) {
            return Some(found);
        }
    }
    None
}

fn walk_library(dir: &Path, sha: &str) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|n| n.to_str()) == Some(sha) {
                return Some(path);
            }
        }
    }
    None
}

impl AssetStatus {
    /// 映射为协议 `AssetRequirement`（期望 / 实际大小与摘要，脱敏路径）。
    pub fn to_requirement(&self) -> AssetRequirement {
        let expected = format!(
            "{} 字节，sha256 {}",
            self.expected_bytes,
            &self.expected_sha256[..12.min(self.expected_sha256.len())]
        );
        let found = match (self.actual_bytes, &self.actual_sha256) {
            (Some(bytes), Some(sha)) => {
                format!("实际 {bytes} 字节，sha256 {}", &sha[..12.min(sha.len())])
            }
            (Some(bytes), None) => format!("实际 {bytes} 字节，摘要不可读"),
            _ => "未在默认目录或显式配置目录发现".to_string(),
        };
        AssetRequirement {
            id: self.consent_id.clone(),
            kind: self.kind.to_string(),
            title: self.title.clone(),
            expected: Some(expected),
            found: Some(found),
        }
    }
}

impl CheckReport {
    /// 映射为协议错误体（供 M1-05 宿主在 open 检查阶段返回）。
    pub fn to_protocol_error(&self) -> Option<studio_protocol::ErrorBody> {
        match &self.outcome {
            CheckOutcome::Ready => None,
            CheckOutcome::ConsentRequired { required } => Some(
                studio_protocol::ErrorBody::new(
                    ErrorCode::ConsentRequired,
                    "以下条款 / 授权尚未确认，确认前不会下载、挂载或应用预设",
                )
                .with_details(studio_protocol::ErrorDetails {
                    required_consents: Some(required.clone()),
                    ..Default::default()
                }),
            ),
            CheckOutcome::MissingAssets { missing } => Some(
                studio_protocol::ErrorBody::new(
                    ErrorCode::MissingAssets,
                    "缺少必需的本机依赖或资源文件",
                )
                .with_details(studio_protocol::ErrorDetails {
                    missing_assets: Some(missing.clone()),
                    ..Default::default()
                }),
            ),
            CheckOutcome::Blocked { required, missing } => Some(
                studio_protocol::ErrorBody::new(
                    ErrorCode::ConsentRequired,
                    "条款 / 授权尚未确认，且存在缺失或损坏的必需资源",
                )
                .with_details(studio_protocol::ErrorDetails {
                    required_consents: Some(required.clone()),
                    missing_assets: Some(missing.clone()),
                    ..Default::default()
                }),
            ),
        }
    }
}
