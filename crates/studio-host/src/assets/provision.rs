//! 准备 / 补齐流程：仅在有效确认后，通过可注入的原版流程补齐缺失依赖。
//!
//! 约束（对齐 `epic-sources.json` policy 与资源计划）：
//! - 确认前不联网、不预取、不探测下载链接；
//! - 不自行发明下载源，不允许任意 URL；默认走原版 Companion / 可配置命令；
//! - 有效缓存不重下、不重转；
//! - 重复 / 并发请求 single-flight，同一资源只执行一次；
//! - 原子 staging：先写入暂存区，校验通过后再替换正式文件；失败保留旧版本，
//!   中断后有效缓存不受影响；
//! - 本模块只编排流程与校验，真实下载 / 转换由注入的 `Provisioner` 实现。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use parking_lot::Mutex;

use super::check::{AssetStatus, CheckOutcome, CheckReport};
use super::config::AssetConfig;
use super::consent::{ConsentStore, RecordState};
use super::digest::sha256_file;
use super::error::{AssetError, ProvisionError};
use super::manifest::{Manifest, ManifestEntry};

/// 准备流程上下文（传给注入的 Provisioner）。
#[derive(Debug, Clone)]
pub struct ProvisionContext {
    /// 是否离线。
    pub offline: bool,
    /// 本机 Companion 包根目录。
    pub packages_root: PathBuf,
    /// 是否允许确认前联网（来自 epic-sources policy；应为 false）。
    pub allow_network_before_consent: bool,
    /// 是否允许任意 URL（应为 false）。
    pub allow_arbitrary_urls: bool,
    /// 优先安装器标识。
    pub preferred_installer: Option<String>,
}

/// 可注入的准备 / 补齐接口。
///
/// 生产实现调用原版 Companion / 原版转换流程（或可配置命令）；测试注入模拟
/// 实现，只在临时目录写小文件。实现**不得**绕过 policy 自行下载或访问任意 URL。
pub trait Provisioner: Send + Sync {
    /// 把指定条目准备到 `staging_path`（暂存区，尚未替换正式位置）。
    fn provision(
        &self,
        entry: &ManifestEntry,
        staging_path: &Path,
        ctx: &ProvisionContext,
    ) -> Result<(), ProvisionError>;
}

/// 默认占位 Provisioner：M1-03 不接入真实 Companion / 转换流程。
///
/// 真实流程由 M1-05 / 后续任务对接原版安装器；在此之前任何补齐请求都明确失败，
/// 不发起网络请求、不复制授权资产。
pub struct DefaultProvisioner {
    /// 可配置的原版命令（如已在本机安装 Companion）；None 表示未配置。
    pub command: Option<PathBuf>,
    pub args: Vec<String>,
}

impl Default for DefaultProvisioner {
    fn default() -> Self {
        Self {
            command: None,
            args: Vec::new(),
        }
    }
}

impl Provisioner for DefaultProvisioner {
    fn provision(
        &self,
        _entry: &ManifestEntry,
        _staging_path: &Path,
        _ctx: &ProvisionContext,
    ) -> Result<(), ProvisionError> {
        match &self.command {
            Some(_) => Err(ProvisionError::Other(
                "可配置命令尚未接入原版 Companion 流程（M1-03 占位）".into(),
            )),
            None => Err(ProvisionError::Other(
                "未配置原版 Companion / 转换流程；M1-03 不自行下载资源".into(),
            )),
        }
    }
}

/// 准备结果汇总。
#[derive(Debug, Clone, Default)]
pub struct PrepareReport {
    /// 本次新补齐并校验通过的条目路径。
    pub provisioned: Vec<String>,
    /// 复用已有有效缓存、未重复下载 / 转换的条目路径。
    pub reused: Vec<String>,
    /// 准备失败的条目（旧版本保留）。
    pub failed: Vec<AssetStatus>,
    /// 缺少有效确认、未进入准备的条目。
    pub skipped_consent: Vec<String>,
    /// Provisioner 实际执行次数（single-flight 合并后）。
    pub provisioner_runs: u32,
}

/// 进程内 single-flight 注册表：同一资源 ID 的并发请求合并到首次执行。
#[derive(Default)]
pub struct SingleFlight {
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl SingleFlight {
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_for(&self, id: &str) -> Arc<Mutex<()>> {
        let mut guards = self.locks.lock();
        guards
            .entry(id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }
}

/// 执行准备 / 补齐。
///
/// 只处理报告中阻塞的必需条目；每项先校验本机确认是否有效，再按 single-flight、
/// 原子 staging + 校验替换的流程补齐。已验证缓存直接复用。
pub fn prepare(
    config: &AssetConfig,
    store: &ConsentStore,
    report: &CheckReport,
    provisioner: &dyn Provisioner,
    flights: &SingleFlight,
) -> Result<PrepareReport, AssetError> {
    let mut out = PrepareReport::default();

    let resources_dir = config
        .resources_dir()
        .ok_or_else(|| AssetError::MissingInput("无法解析仓库 resources 目录".into()))?;
    let manifest = Manifest::read(&resources_dir)?;
    let entries: HashMap<&str, &ManifestEntry> = manifest
        .files
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();

    let blocking: Vec<&AssetStatus> = report
        .assets
        .iter()
        .filter(|a| a.required && a.state.blocking())
        .collect();

    // 已有有效缓存的必需条目直接计入复用，不重复下载 / 转换。
    for asset in &report.assets {
        if !asset.required {
            continue;
        }
        if matches!(
            asset.state,
            super::check::AssetState::Verified | super::check::AssetState::VerifiedLegacy
        ) {
            out.reused.push(asset.path.clone());
        }
    }

    if blocking.is_empty() {
        return Ok(out);
    }

    let ctx = ProvisionContext {
        offline: config.offline,
        packages_root: config
            .package_candidates()
            .into_iter()
            .next()
            .unwrap_or_else(|| PathBuf::from(".")),
        allow_network_before_consent: false,
        allow_arbitrary_urls: false,
        preferred_installer: Some("Humanoit Companion".to_string()),
    };

    for asset in blocking {
        // 1) 确认校验：无头入参不能代替本机人工确认。
        let digest = current_digest(report, &asset.consent_id);
        let state = store.state_for(&asset.consent_id, &digest);
        let confirmed = matches!(state, RecordState::Accepted);
        if !confirmed {
            out.skipped_consent.push(asset.path.clone());
            continue;
        }

        // 2) 离线拒绝。
        if ctx.offline {
            return Err(AssetError::OfflineUnavailable(asset.path.clone()));
        }

        // 3) single-flight：同 ID 并发合并。
        let flight = flights.lock_for(&asset.consent_id);
        let _guard = flight.lock();

        let Some(entry) = entries.get(asset.path.as_str()).copied() else {
            return Err(AssetError::Internal(format!(
                "清单条目缺失：{}",
                asset.path
            )));
        };

        // 4) 再次检查正式缓存：可能已被前一次并发请求补齐。
        let final_path = ctx.packages_root.join(&asset.path);
        if verify_file(&final_path, entry) {
            out.reused.push(asset.path.clone());
            continue;
        }

        // 5) 原子 staging：暂存 → 校验 → 替换；失败保留旧版。
        let staging_dir = ctx.packages_root.join(".staging").join(&asset.consent_id);
        let staging_path = staging_dir.join(&asset.path);
        if staging_dir.exists() {
            let _ = std::fs::remove_dir_all(&staging_dir);
        }
        let staging_parent = staging_path.parent().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::InvalidInput, "暂存路径缺少父目录")
        })?;
        std::fs::create_dir_all(staging_parent)?;

        match provisioner.provision(entry, &staging_path, &ctx) {
            Ok(()) => {
                if !verify_file(&staging_path, entry) {
                    let _ = std::fs::remove_dir_all(&staging_dir);
                    out.failed.push(asset.clone());
                    continue;
                }
                if let Some(parent) = final_path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                std::fs::rename(&staging_path, &final_path)?;
                let _ = std::fs::remove_dir_all(&staging_dir);
                out.provisioned.push(asset.path.clone());
                out.provisioner_runs += 1;
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&staging_dir);
                out.failed.push(asset.clone());
                return Err(AssetError::Provision(e));
            }
        }
    }

    Ok(out)
}

/// 便捷入口：先只读检查，再在有效确认后准备。
pub fn ensure(
    config: &AssetConfig,
    store: &ConsentStore,
    provisioner: &dyn Provisioner,
    flights: &SingleFlight,
) -> Result<(CheckReport, PrepareReport), AssetError> {
    let report = super::check::check(config, &[], store)?;
    if matches!(report.outcome, CheckOutcome::Ready) {
        return Ok((report, PrepareReport::default()));
    }
    let prepared = prepare(config, store, &report, provisioner, flights)?;
    Ok((report, prepared))
}

fn current_digest(report: &CheckReport, consent_id: &str) -> String {
    report
        .consents
        .iter()
        .find(|c| c.id == consent_id)
        .map(|c| c.terms_digest.clone())
        .unwrap_or_else(|| "unavailable".to_string())
}

/// 校验正式 / 暂存文件是否命中主记录或兼容记录。
fn verify_file(path: &Path, entry: &ManifestEntry) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    let Ok(actual_sha) = sha256_file(path) else {
        return false;
    };
    let actual_bytes = meta.len();
    entry
        .allowed_records()
        .iter()
        .any(|(b, s)| actual_bytes == *b && actual_sha == *s)
}
