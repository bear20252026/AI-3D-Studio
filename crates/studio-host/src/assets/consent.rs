//! 条款 / 授权选择的本机记录与匹配。
//!
//! 记录按「用户、资源 ID、资源版本、条款摘要、选择、时间」落到本机状态文件
//! （跨平台用户配置目录，可用 `STUDIO_STATE_DIR` 覆盖以便测试），**不写入仓库**。
//!
//! 安全约束：
//! - 只有本机人工确认入口（TTY 交互）写入的 `accepted` 记录才算有效确认；
//! - `accepted_consents` 只能匹配已由本机记录的有效确认，不匹配 → 仍需确认；
//! - 条款摘要（SHA-256）改变后旧记录失效，必须重新确认；
//! - 无头 / 非交互调用绝不能凭记录或入参伪造用户接受。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

use super::config::AssetConfig;
use super::error::AssetError;
use super::time::now_rfc3339;

/// 一项待确认资源的静态目录元数据（与 `resources/manifest.json`、
/// `resources/epic-sources.json` 对齐）。
#[derive(Debug, Clone)]
pub struct ConsentSpec {
    /// 稳定标识（协议 `ConsentRequirement.id`）。
    pub id: &'static str,
    /// 展示标题。
    pub title: &'static str,
    /// 发布者。
    pub publisher: &'static str,
    /// 用途说明。
    pub purpose: &'static str,
    /// 资源 / 版本标识。
    pub version: &'static str,
    /// 来源标识（发行方 / 资源出处）。
    pub source: &'static str,
    /// 条款文件相对 `notices/` 的路径。
    pub notice_rel: &'static str,
    /// 是否为运行人体功能所必需。
    pub required: bool,
    /// 资源类别（协议 `AssetRequirement.kind`）。
    pub asset_kind: &'static str,
    /// 绑定的 manifest 分组。
    pub groups: &'static [&'static str],
    /// 绑定的 manifest 分发方式（可选）。
    pub distribution: Option<&'static str>,
}

/// 三项确认目录（顺序即交互向导展示顺序）。
pub fn catalog() -> &'static [ConsentSpec] {
    &[
        ConsentSpec {
            id: "epic-metahuman",
            title: "Epic Games · 角色基础数据",
            publisher: "Epic Games",
            purpose: "使用本机已校验的 MetaHuman 角色基础数据；缺失时经原版 Companion 从 Epic 官方来源补齐并在本机转换。",
            version: "UE 5.9 / revision 6f69c11",
            source: "Epic Games · Unreal Engine dependency manifest",
            notice_rel: "Unreal-Engine.txt",
            required: true,
            asset_kind: "package",
            groups: &["character"],
            distribution: Some("companion"),
        },
        ConsentSpec {
            id: "sora-05-face",
            title: "Humanoit · Sora 05 脸型",
            publisher: "Humanoit",
            purpose: "启用随包提供的 Sora 05 脸型与外观设置。",
            version: "v1",
            source: "Humanoit Content Library",
            notice_rel: "Humanoit-Content.md",
            required: false,
            asset_kind: "face",
            groups: &["sora-05"],
            distribution: None,
        },
        ConsentSpec {
            id: "shadow-blonde-hair",
            title: "Humanoit · Shadow Blonde 发型",
            publisher: "Humanoit",
            purpose: "启用随包提供的 Shadow Blonde · Layered Waves 发型及配套预览图（两份文件成对校验、同时启用）。",
            version: "v1",
            source: "Humanoit Content Library",
            notice_rel: "Humanoit-Content.md",
            required: false,
            asset_kind: "hair",
            groups: &["shadow-blonde"],
            distribution: None,
        },
    ]
}

/// 按 ID 取目录项。
pub fn spec_by_id(id: &str) -> Option<&'static ConsentSpec> {
    catalog().iter().find(|s| s.id == id)
}

/// 记录的用户选择。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConsentDecision {
    /// 用户接受条款并启用该资源。
    Accepted,
    /// 用户暂时跳过（不删除原件，可稍后在设置中重新选择）。
    Skipped,
}

/// 本机一条确认记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsentRecord {
    /// 资源 ID。
    pub id: String,
    /// 本机用户标识（仅本机保存，不上报）。
    pub user: String,
    /// 资源版本标识。
    pub resource_version: String,
    /// 条款摘要（条款文件 SHA-256）；摘要变化即失效。
    pub terms_digest: String,
    /// 条款文件相对路径。
    pub terms_notice: String,
    /// 本次选择。
    pub decision: ConsentDecision,
    /// 记录时间（UTC RFC3339）。
    pub decided_at: String,
    /// 写入入口（如 `studio-asset-consent`）。
    pub recorded_by: String,
}

/// 状态文件结构。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConsentStore {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    records: BTreeMap<String, ConsentRecord>,
}

/// 记录在本机的有效性判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordState {
    /// 无记录。
    Unknown,
    /// 有效接受记录，条款摘要一致。
    Accepted,
    /// 用户曾跳过。
    Skipped,
    /// 条款已更新，旧记录失效，需重新确认。
    TermsChanged,
    /// 记录内容损坏 / 不完整。
    RecordInvalid,
}

impl ConsentStore {
    /// 读取本机状态文件；文件不存在时返回空记录（不报错）。
    pub fn load(config: &AssetConfig) -> Result<Self, AssetError> {
        let Some(file) = config.state_file() else {
            return Ok(Self::default());
        };
        if !file.is_file() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&file)?;
        if text.trim().is_empty() {
            return Ok(Self::default());
        }
        let store: ConsentStore = serde_json::from_str(&text)
            .map_err(|e| AssetError::StateParse(e.to_string()))?;
        Ok(store)
    }

    /// 写入本机状态文件（创建状态目录；不进入仓库）。
    pub fn save(&self, config: &AssetConfig) -> Result<(), AssetError> {
        let Some(file) = config.state_file() else {
            return Err(AssetError::Internal("无法解析本机状态目录".to_string()));
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| AssetError::StateParse(e.to_string()))?;
        std::fs::write(&file, text)?;
        Ok(())
    }

    /// 写入 / 更新一条记录（由本机人工入口调用；库内其他路径不得伪造 accepted）。
    pub fn record(
        &mut self,
        spec: &ConsentSpec,
        decision: ConsentDecision,
        resource_version: &str,
        terms_digest: &str,
        recorded_by: &str,
    ) {
        let record = ConsentRecord {
            id: spec.id.to_string(),
            user: local_user(),
            resource_version: resource_version.to_string(),
            terms_digest: terms_digest.to_string(),
            terms_notice: spec.notice_rel.to_string(),
            decision,
            decided_at: now_rfc3339(),
            recorded_by: recorded_by.to_string(),
        };
        self.records.insert(spec.id.to_string(), record);
        self.version = 1;
    }

    /// 取某资源的记录。
    pub fn get(&self, id: &str) -> Option<&ConsentRecord> {
        self.records.get(id)
    }

    /// 判定某记录相对当前条款摘要的有效性。
    pub fn state_for(&self, id: &str, current_digest: &str) -> RecordState {
        let Some(record) = self.get(id) else {
            return RecordState::Unknown;
        };
        if record.terms_digest.is_empty() || record.resource_version.is_empty() {
            return RecordState::RecordInvalid;
        }
        if record.terms_digest != current_digest {
            return RecordState::TermsChanged;
        }
        match record.decision {
            ConsentDecision::Accepted => RecordState::Accepted,
            ConsentDecision::Skipped => RecordState::Skipped,
        }
    }

    /// 是否存在与当前条款摘要一致的有效接受记录。
    pub fn is_valid_accepted(&self, id: &str, current_digest: &str) -> bool {
        self.state_for(id, current_digest) == RecordState::Accepted
    }
}

/// 本机用户标识：优先环境变量，缺省 `local-user`；只用于本机记录，不上报网络。
fn local_user() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "local-user".to_string())
}

/// 供测试构造隔离状态文件路径。
pub fn state_path(config: &AssetConfig) -> Option<PathBuf> {
    config.state_file()
}
