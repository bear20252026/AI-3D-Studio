//! 对外状态视图：供 08 观察窗口 / 首次启动页渲染的结构化状态。
//!
//! 视图只携带发布者、用途、版本、来源、条款、本机状态与核对结果；不输出本机
//! 账号、私有绝对路径或凭据。路径按配置相对化 / 脱敏。

use serde::Serialize;

use super::check::{AssetStatus, CheckReport};
use super::config::AssetConfig;
use super::consent::ConsentStore;
use super::time::now_rfc3339;

/// 单项资源的首次启动视图。
#[derive(Debug, Clone, Serialize)]
pub struct ResourceView {
    pub id: String,
    pub title: String,
    pub publisher: String,
    pub purpose: String,
    pub version: String,
    pub source: String,
    pub terms: TermsView,
    pub required: bool,
    pub local_state: String,
    pub confirmed: bool,
    pub assets: Vec<AssetView>,
}

/// 条款视图。
#[derive(Debug, Clone, Serialize)]
pub struct TermsView {
    pub notice: String,
    pub digest: String,
    pub digest_match: Option<bool>,
}

/// 单条目核对视图。
#[derive(Debug, Clone, Serialize)]
pub struct AssetView {
    pub path: String,
    pub state: String,
    pub required: bool,
    pub expected_bytes: u64,
    pub expected_sha256: String,
    pub actual_bytes: Option<u64>,
    pub actual_sha256: Option<String>,
}

/// 首次启动状态样例结构（08 直接消费）。
#[derive(Debug, Clone, Serialize)]
pub struct FirstRunStatus {
    pub generated_at: String,
    pub offline: bool,
    pub resources: Vec<ResourceView>,
}

/// 由检查报告生成首次启动状态视图。
pub fn build_status(config: &AssetConfig, report: &CheckReport) -> FirstRunStatus {
    let resources = report
        .consents
        .iter()
        .map(|c| ResourceView {
            id: c.id.clone(),
            title: c.title.clone(),
            publisher: c.publisher.clone(),
            purpose: c.purpose.clone(),
            version: c.version.clone(),
            source: c.source.clone(),
            terms: TermsView {
                notice: c.notice.clone(),
                digest: c.terms_digest.clone(),
                digest_match: c.terms_match,
            },
            required: c.required,
            local_state: format!("{:?}", c.local_state),
            confirmed: c.confirmed,
            assets: c.bound_assets.iter().map(asset_view).collect(),
        })
        .collect();

    FirstRunStatus {
        generated_at: now_rfc3339(),
        offline: config.offline,
        resources,
    }
}

fn asset_view(asset: &AssetStatus) -> AssetView {
    AssetView {
        path: asset.path.clone(),
        state: format!("{:?}", asset.state),
        required: asset.required,
        expected_bytes: asset.expected_bytes,
        expected_sha256: asset.expected_sha256.clone(),
        actual_bytes: asset.actual_bytes,
        actual_sha256: asset.actual_sha256.clone(),
    }
}

/// 便捷方法：读取本机记录并生成状态视图（供 08 / CLI 直接调用）。
pub fn status_view(
    config: &AssetConfig,
    store: &ConsentStore,
) -> Result<FirstRunStatus, super::error::AssetError> {
    let report = super::check::check(config, &[], store)?;
    Ok(build_status(config, &report))
}
