//! M1-03 资源模块集成测试（模拟文件，临时目录隔离）。
//!
//! 运行：`cargo test -p studio-host --test assets`
//!
//! 范围说明：
//! - 下列用例全部使用临时目录中的小模拟文件，不触碰真实 Companion 缓存、
//!   授权资产目录或用户配置目录；不发起任何网络请求。
//! - 真实仓库随附资源（Sora 05、Shadow Blonde 原件）的只读核对见
//!   `check_real_repo_bundled`（仅在读得到仓库 `resources/` 时运行）。
//! - 未覆盖：真实 Companion / 转换流程、真实 Epic 授权资产、Windows 真实路径。

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};

use studio_host::assets::digest::sha256_hex;
use studio_host::assets::{
    build_status, catalog, check, prepare, spec_by_id, AssetConfig, AssetError, ConsentDecision,
    ConsentStore, DefaultProvisioner, InteractOutcome, ManifestEntry, ProvisionContext,
    ProvisionError, Provisioner, RecordState, SingleFlight,
};

// —— 模拟夹具 ——

struct Fixture {
    config: AssetConfig,
    notices_dir: PathBuf,
    packages_dir: PathBuf,
}

const HELLO: &[u8] = b"hello";

fn manifest_json(sha: &str) -> serde_json::Value {
    serde_json::json!({
        "humanoit": "test",
        "threadfit": "test",
        "files": [
            {"group": "character", "path": "Runtime/dna/assembly-v1.bin",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "companion"},
            {"group": "sora-05", "path": "Addons/faces/sora-05.face",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "included"},
            {"group": "shadow-blonde", "path": "Addons/hairstyles/shadow-blonde.hair",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "included"},
            {"group": "shadow-blonde", "path": "Addons/hairstyles/shadow-blonde.jpg",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "included"},
            {"group": "skin", "path": "Skin/surface-0-2048.bin",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "optional-not-installed"},
            {"group": "export", "path": "output/audit/old.glb",
             "bytes": HELLO.len(), "sha256": sha, "distribution": "local-export"}
        ]
    })
}

fn epic_sources_json(terms_digest: &str) -> serde_json::Value {
    serde_json::json!({
        "schemaVersion": 1,
        "status": "planning-only",
        "publisher": "Epic Games",
        "engineVersion": "5.9",
        "revision": "test",
        "terms": {
            "name": "Unreal Engine EULA",
            "date": "2026-12-10",
            "path": "Unreal-Engine.txt",
            "sha256": terms_digest,
            "url": "https://example.invalid/eula"
        },
        "policy": {
            "explicitUserConsentRequired": true,
            "allowNetworkBeforeConsent": false,
            "allowRedirects": false,
            "allowArbitraryUrls": false,
            "bundleRawFiles": false,
            "reuseVerifiedFiles": true,
            "preferredInstaller": "Humanoit Companion"
        },
        "totals": {"archives": 0, "compressedBytes": 0, "inputs": 0,
                   "inputBytes": 0, "standardOutputs": 1, "standardOutputBytes": 0}
    })
}

fn temp_root(tag: &str) -> PathBuf {
    let pid = env::var("PID").unwrap_or_else(|_| "0".into());
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    env::temp_dir().join(format!("studio-assets-{tag}-{pid}-{nanos}"))
}

/// 构造模拟夹具：可选择预置 Companion 文件（有效 / 损坏）。
fn build_fixture(preset: Option<Preset>) -> Fixture {
    let root = temp_root("fx");
    let resources_dir = root.join("resources");
    let notices_dir = root.join("notices");
    let packages_dir = root.join("packages");
    let state_dir = root.join("state");
    for dir in [&resources_dir, &notices_dir, &packages_dir, &state_dir] {
        fs::create_dir_all(dir).unwrap();
    }

    let sha = sha256_hex(HELLO);
    fs::write(
        resources_dir.join("manifest.json"),
        serde_json::to_string_pretty(&manifest_json(&sha)).unwrap(),
    )
    .unwrap();

    // 随附模拟原件（小文件，HELLO 字节）。
    for rel in [
        "Addons/faces/sora-05.face",
        "Addons/hairstyles/shadow-blonde.hair",
        "Addons/hairstyles/shadow-blonde.jpg",
    ] {
        let path = resources_dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, HELLO).unwrap();
    }

    let epic_terms = "epic terms v1";
    let terms_digest = sha256_hex(epic_terms.as_bytes());
    fs::write(notices_dir.join("Unreal-Engine.txt"), epic_terms).unwrap();
    fs::write(
        notices_dir.join("Humanoit-Content.md"),
        "humanoit content terms v1",
    )
    .unwrap();
    fs::write(
        resources_dir.join("epic-sources.json"),
        serde_json::to_string_pretty(&epic_sources_json(&terms_digest)).unwrap(),
    )
    .unwrap();

    if let Some(preset) = preset {
        let companion = packages_dir.join("Runtime/dna/assembly-v1.bin");
        fs::create_dir_all(companion.parent().unwrap()).unwrap();
        match preset {
            Preset::Valid => fs::write(&companion, HELLO).unwrap(),
            Preset::Corrupted => fs::write(&companion, b"wrong-content").unwrap(),
        }
    }

    let config = AssetConfig::for_test(
        resources_dir.clone(),
        notices_dir.clone(),
        packages_dir.clone(),
        state_dir.clone(),
    );

    Fixture {
        config,
        notices_dir,
        packages_dir,
    }
}

enum Preset {
    Valid,
    Corrupted,
}

// —— 模拟 Provisioner ——

struct MockProvisioner {
    writes: Arc<Mutex<Vec<String>>>,
    runs: Arc<AtomicUsize>,
    fail: Arc<AtomicBool>,
    content: Vec<u8>,
}

impl MockProvisioner {
    fn new(content: Vec<u8>) -> Self {
        Self {
            writes: Arc::new(Mutex::new(Vec::new())),
            runs: Arc::new(AtomicUsize::new(0)),
            fail: Arc::new(AtomicBool::new(false)),
            content,
        }
    }
}

impl Provisioner for MockProvisioner {
    fn provision(
        &self,
        entry: &ManifestEntry,
        staging_path: &Path,
        _ctx: &ProvisionContext,
    ) -> Result<(), ProvisionError> {
        self.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(ProvisionError::Other("mock provision failure".into()));
        }
        fs::write(staging_path, &self.content).map_err(|e| ProvisionError::Other(e.to_string()))?;
        self.writes.lock().unwrap().push(entry.path.clone());
        Ok(())
    }
}

// —— 用例 ——

#[test]
fn fresh_check_reports_consent_required_and_missing_required() {
    let fx = build_fixture(None);
    let store = ConsentStore::load(&fx.config).unwrap();
    let report = check(&fx.config, &[], &store).unwrap();

    // 随附脸型 / 发型成对核对通过。
    let face = report
        .assets
        .iter()
        .find(|a| a.path.contains("sora-05.face"))
        .unwrap();
    let hair = report
        .assets
        .iter()
        .find(|a| a.path.contains("shadow-blonde.hair"))
        .unwrap();
    let preview = report
        .assets
        .iter()
        .find(|a| a.path.contains("shadow-blonde.jpg"))
        .unwrap();
    assert!(matches!(
        face.state,
        studio_host::assets::AssetState::Verified
    ));
    assert!(matches!(
        hair.state,
        studio_host::assets::AssetState::Verified
    ));
    assert!(matches!(
        preview.state,
        studio_host::assets::AssetState::Verified
    ));

    // Companion 必需条目缺失。
    let epic = report
        .assets
        .iter()
        .find(|a| a.path.contains("assembly-v1.bin"))
        .unwrap();
    assert!(epic.state.blocking());

    // 三项均未确认。
    for c in &report.consents {
        assert!(!c.confirmed);
    }
    assert!(matches!(
        report.outcome,
        studio_host::assets::CheckOutcome::Blocked { .. }
    ));
}

#[test]
fn accepted_consents_in_request_do_not_forge_consent() {
    let fx = build_fixture(None);
    let store = ConsentStore::load(&fx.config).unwrap();
    // 入参携带 ID，但本机无有效记录：不得视为已确认。
    let report = check(&fx.config, &["epic-metahuman".into()], &store).unwrap();
    let epic = report
        .consents
        .iter()
        .find(|c| c.id == "epic-metahuman")
        .unwrap();
    assert!(!epic.confirmed);
    assert!(epic.requested);
    assert!(matches!(
        report.outcome,
        studio_host::assets::CheckOutcome::Blocked { .. }
    ));
}

#[test]
fn all_skipped_records_are_not_confirmed() {
    let fx = build_fixture(None);
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();

    for spec in catalog() {
        let spec_digest = report0
            .consents
            .iter()
            .find(|c| c.id == spec.id)
            .map(|c| c.terms_digest.clone())
            .unwrap();
        store.record(
            spec,
            ConsentDecision::Skipped,
            "v1",
            &spec_digest,
            "test-entry",
        );
    }
    store.save(&fx.config).unwrap();

    let report = check(&fx.config, &[], &store).unwrap();
    for c in &report.consents {
        assert_eq!(c.local_state, RecordState::Skipped);
        assert!(!c.confirmed);
    }
}

#[test]
fn terms_change_invalidates_old_acceptance() {
    let fx = build_fixture(None);
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();
    let digest = report0.consents[0].terms_digest.clone();

    let epic = spec_by_id("epic-metahuman").unwrap();
    store.record(epic, ConsentDecision::Accepted, "v1", &digest, "test-entry");
    store.save(&fx.config).unwrap();

    // 条款文件被更新 → 摘要变化。
    fs::write(fx.notices_dir.join("Unreal-Engine.txt"), "epic terms v2").unwrap();
    let report = check(&fx.config, &[], &store).unwrap();
    let epic_status = report
        .consents
        .iter()
        .find(|c| c.id == "epic-metahuman")
        .unwrap();
    assert_eq!(epic_status.local_state, RecordState::TermsChanged);
    assert!(!epic_status.confirmed);
}

#[test]
fn corrupted_companion_file_is_diagnosed() {
    let fx = build_fixture(Some(Preset::Corrupted));
    let store = ConsentStore::load(&fx.config).unwrap();
    let report = check(&fx.config, &[], &store).unwrap();
    let epic = report
        .assets
        .iter()
        .find(|a| a.path.contains("assembly-v1.bin"))
        .unwrap();
    assert!(matches!(
        epic.state,
        studio_host::assets::AssetState::Corrupted
    ));
    assert!(epic.actual_bytes.is_some());
    assert!(epic.actual_sha256.is_some());
}

#[test]
fn offline_prepare_is_refused() {
    let fx = build_fixture(None);
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();
    let digest = report0.consents[0].terms_digest.clone();
    let epic = spec_by_id("epic-metahuman").unwrap();
    store.record(epic, ConsentDecision::Accepted, "v1", &digest, "test-entry");

    let report = check(&fx.config, &[], &store).unwrap();
    let flights = SingleFlight::new();
    let err = prepare(
        &fx.config,
        &store,
        &report,
        &DefaultProvisioner::default(),
        &flights,
    )
    .unwrap_err();
    assert!(matches!(err, AssetError::OfflineUnavailable(_)));
}

#[test]
fn prepare_provisions_only_after_valid_consent_and_reuses_cache() {
    let mut fx = build_fixture(None);
    fx.config.offline = false;
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();
    let digest = report0.consents[0].terms_digest.clone();
    let epic = spec_by_id("epic-metahuman").unwrap();
    store.record(epic, ConsentDecision::Accepted, "v1", &digest, "test-entry");

    let report = check(&fx.config, &[], &store).unwrap();
    let mock = Arc::new(MockProvisioner::new(HELLO.to_vec()));
    let flights = SingleFlight::new();

    let first = prepare(&fx.config, &store, &report, mock.as_ref(), &flights).unwrap();
    assert_eq!(first.provisioned.len(), 1);
    assert_eq!(first.reused.len(), 0);
    assert_eq!(mock.runs.load(std::sync::atomic::Ordering::SeqCst), 1);

    let final_path = fx.packages_dir.join("Runtime/dna/assembly-v1.bin");
    assert!(final_path.is_file());
    assert_eq!(fs::read(&final_path).unwrap(), HELLO);

    // 第二次：有效缓存复用，不再调用 Provisioner。
    let report2 = check(&fx.config, &[], &store).unwrap();
    let second = prepare(&fx.config, &store, &report2, mock.as_ref(), &flights).unwrap();
    assert_eq!(second.provisioned.len(), 0);
    assert_eq!(second.reused.len(), 1);
    assert_eq!(mock.runs.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn concurrent_prepare_requests_merge_to_one_run() {
    let mut fx = build_fixture(None);
    fx.config.offline = false;
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();
    let digest = report0.consents[0].terms_digest.clone();
    let epic = spec_by_id("epic-metahuman").unwrap();
    store.record(epic, ConsentDecision::Accepted, "v1", &digest, "test-entry");
    store.save(&fx.config).unwrap();

    let mock = Arc::new(MockProvisioner::new(HELLO.to_vec()));
    let flights = Arc::new(SingleFlight::new());
    let config = fx.config.clone();

    let mut handles = Vec::new();
    for _ in 0..4 {
        let mock = mock.clone();
        let flights = flights.clone();
        let thread_config = config.clone();
        handles.push(std::thread::spawn(move || {
            let store = ConsentStore::load(&thread_config).unwrap();
            let report = check(&thread_config, &[], &store).unwrap();
            prepare(&thread_config, &store, &report, mock.as_ref(), &flights).unwrap()
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(mock.runs.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(mock.writes.lock().unwrap().len(), 1);
}

#[test]
fn valid_cache_is_reused_and_not_replaced_by_failing_provision() {
    let mut fx = build_fixture(Some(Preset::Valid));
    fx.config.offline = false;
    let mut store = ConsentStore::load(&fx.config).unwrap();
    let report0 = check(&fx.config, &[], &store).unwrap();
    let digest = report0.consents[0].terms_digest.clone();
    let epic = spec_by_id("epic-metahuman").unwrap();
    store.record(epic, ConsentDecision::Accepted, "v1", &digest, "test-entry");

    let report = check(&fx.config, &[], &store).unwrap();
    let mock = Arc::new(MockProvisioner::new(HELLO.to_vec()));
    mock.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    let flights = SingleFlight::new();

    let outcome = prepare(&fx.config, &store, &report, mock.as_ref(), &flights).unwrap();
    // 已有有效缓存：计入复用，不触发失败的补齐；旧版本未被破坏。
    assert_eq!(outcome.reused.len(), 1);
    assert_eq!(outcome.provisioned.len(), 0);
    let final_path = fx.packages_dir.join("Runtime/dna/assembly-v1.bin");
    assert_eq!(fs::read(&final_path).unwrap(), HELLO);
}

#[test]
fn non_tty_interactive_entry_is_rejected() {
    let fx = build_fixture(None);
    let err = studio_host::assets::run_interactive_console(&fx.config).unwrap_err();
    assert!(matches!(err, AssetError::NotInteractive));
}

#[test]
fn first_run_status_view_is_serializable_and_redacted() {
    let fx = build_fixture(None);
    let store = ConsentStore::load(&fx.config).unwrap();
    let report = check(&fx.config, &[], &store).unwrap();
    let status = build_status(&fx.config, &report);
    let json = serde_json::to_string_pretty(&status).unwrap();
    assert!(json.contains("epic-metahuman"));
    assert!(json.contains("sora-05-face"));
    assert!(json.contains("shadow-blonde-hair"));
    // 不泄漏本机主目录 / 账号前缀。
    assert!(!json.contains(&format!("{}/", env::var("HOME").unwrap_or_default())));
}

#[test]
fn real_repo_bundled_assets_pass_readonly_check() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources/manifest.json");
    if !manifest.is_file() {
        eprintln!("跳过：未找到仓库 resources/manifest.json");
        return;
    }
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources");
    let notices = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../notices");
    let state = temp_root("real-state");
    let config = AssetConfig::for_test(resources, notices, temp_root("real-pkgs"), state);
    let store = ConsentStore::load(&config).unwrap();
    let report = check(&config, &[], &store).unwrap();

    for expected in ["sora-05.face", "shadow-blonde.hair", "shadow-blonde.jpg"] {
        let asset = report
            .assets
            .iter()
            .find(|a| a.path.contains(expected))
            .unwrap();
        assert!(
            matches!(asset.state, studio_host::assets::AssetState::Verified),
            "{expected} 状态 {:?}",
            asset.state
        );
    }
}

#[test]
fn interactive_outcome_type_is_defined() {
    // 编译期占位：确保 InteractOutcome 类型导出可用。
    let _ = InteractOutcome::SkippedAll;
}
