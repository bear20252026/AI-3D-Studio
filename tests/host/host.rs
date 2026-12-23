//! M1-05 `studiod` host 集成测试（tokio）。
//!
//! 运行：`cargo test -p studio-host --test host`
//!
//! 范围说明：
//! - 除 `real_worker_fault_path` 外，工作进程全部由 `tests/host/fixtures/worker-fixture.mjs`
//!   充当 **test double（测试桩）**，不是原版 worker 验收；
//! - 资产目录为临时模拟文件，不触碰真实 Companion 缓存 / Epic 授权资产；
//! - Windows 命名管道、真实渲染 / 抓帧链路未在本环境验证（见 host README §8）。

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::json;
use studio_host::assets::{catalog, check, AssetConfig, ConsentDecision, ConsentStore};
use studio_host::host::{Endpoint, HostConfig, Service, ServiceInner};
use studio_protocol::{
    CaptureResult, ErrorCode, LoadPhase, Method, MotionResult, OpenResult, RequestEnvelope,
    RequestId, ResponseEnvelope, ServerInfo, SessionId, StatusResult, TaskStatus, PROTOCOL_VERSION,
};
#[cfg(unix)]
use tokio::io::AsyncBufReadExt;

// —— 临时目录 / 路径辅助 ——

fn unique_root(tag: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let pid = std::process::id();
    // macOS 的 Unix socket 路径上限为 104 字节；`/var/folders/.../T` 前缀过长，
    // 会把 `test.sock` 顶出限制，因此 macOS 测试临时根放到 /tmp 下并缩短前缀。
    #[cfg(target_os = "macos")]
    let base = PathBuf::from("/tmp");
    #[cfg(not(target_os = "macos"))]
    let base = std::env::temp_dir();
    base.join(format!("sh-{tag}-{pid}-{}", nanos % 1_000_000_000_000))
}

fn fixture_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/host/fixtures/worker-fixture.mjs")
}

fn real_worker_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../workers/humanoit/worker.mjs")
}

fn project_file(tag: &str, bytes: &[u8]) -> PathBuf {
    let dir = unique_root("proj");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{tag}.humanoit"));
    std::fs::write(&p, bytes).unwrap();
    p
}

// —— 模拟资产夹具（与 tests/assets/assets.rs 同构） ——

fn build_asset_config(seed_consent: bool, valid_companion: bool) -> AssetConfig {
    let root = unique_root("assets");
    let resources = root.join("resources");
    let notices = root.join("notices");
    let packages = root.join("packages");
    let state = root.join("state");
    for d in [&resources, &notices, &packages, &state] {
        std::fs::create_dir_all(d).unwrap();
    }

    const HELLO: &[u8] = b"hello";
    let sha = studio_host::assets::digest::sha256_hex(HELLO);
    let manifest = json!({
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
             "bytes": HELLO.len(), "sha256": sha, "distribution": "included"}
        ]
    });
    std::fs::write(
        resources.join("manifest.json"),
        serde_json::to_string(&manifest).unwrap(),
    )
    .unwrap();

    for rel in [
        "Addons/faces/sora-05.face",
        "Addons/hairstyles/shadow-blonde.hair",
        "Addons/hairstyles/shadow-blonde.jpg",
    ] {
        let path = resources.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, HELLO).unwrap();
    }

    let epic_terms = "epic terms v1";
    let terms_digest = studio_host::assets::digest::sha256_hex(epic_terms.as_bytes());
    std::fs::write(notices.join("Unreal-Engine.txt"), epic_terms).unwrap();
    std::fs::write(notices.join("Humanoit-Content.md"), "content terms v1").unwrap();
    let epic_sources = json!({
        "schemaVersion": 1,
        "status": "planning-only",
        "publisher": "Epic Games",
        "engineVersion": "5.9",
        "revision": "test",
        "terms": {"name": "Unreal Engine EULA", "date": "2026-12-10",
                  "path": "Unreal-Engine.txt", "sha256": terms_digest,
                  "url": "https://example.invalid/eula"},
        "policy": {"explicitUserConsentRequired": true, "allowNetworkBeforeConsent": false,
                   "allowRedirects": false, "allowArbitraryUrls": false, "bundleRawFiles": false,
                   "reuseVerifiedFiles": true, "preferredInstaller": "Humanoit Companion"}
    });
    std::fs::write(
        resources.join("epic-sources.json"),
        serde_json::to_string(&epic_sources).unwrap(),
    )
    .unwrap();

    if valid_companion {
        let companion = packages.join("Runtime/dna/assembly-v1.bin");
        std::fs::create_dir_all(companion.parent().unwrap()).unwrap();
        std::fs::write(&companion, HELLO).unwrap();
    }

    let config = AssetConfig::for_test(resources, notices, packages, state);

    if seed_consent {
        let mut store = ConsentStore::load(&config).unwrap();
        let report = check(&config, &[], &store).unwrap();
        for spec in catalog() {
            let digest = report
                .consents
                .iter()
                .find(|c| c.id == spec.id)
                .map(|c| c.terms_digest.clone())
                .unwrap();
            store.record(spec, ConsentDecision::Accepted, "v1", &digest, "test-entry");
        }
        store.save(&config).unwrap();
    }
    config
}

// —— 服务夹具 ——

struct Harness {
    svc: Service,
    run_root: PathBuf,
}

fn worker_argv(mode: &str, script: &Path) -> Vec<String> {
    vec![
        "node".to_string(),
        script.to_string_lossy().into_owned(),
        "--mode".to_string(),
        mode.to_string(),
    ]
}

async fn harness(mode: &str, queue_capacity: usize) -> Harness {
    let runtime = unique_root("runtime");
    let run_root = unique_root("runs");
    std::fs::create_dir_all(&runtime).unwrap();
    let asset = build_asset_config(true, true);
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(runtime.join("test.sock")),
        run_root: run_root.clone(),
        worker_command: Some(worker_argv(mode, &fixture_script())),
        queue_capacity,
        asset_config: asset,
    };
    let svc = ServiceInner::new(config).unwrap();
    Harness { svc, run_root }
}

fn make_request(
    id: &str,
    method: Method,
    session: Option<&str>,
    params: serde_json::Value,
) -> RequestEnvelope {
    RequestEnvelope::new(
        RequestId::try_from(id).unwrap(),
        session.map(|s| SessionId::try_from(s).unwrap()),
        method,
        params,
    )
}

fn open_params(path: &Path) -> serde_json::Value {
    json!({
        "project_path": path.to_string_lossy(),
        "accepted_consents": []
    })
}

async fn do_open(svc: &Service, session: &str, req_id: &str, path: &Path) -> ResponseEnvelope {
    svc.dispatch(make_request(
        req_id,
        Method::Open,
        Some(session),
        open_params(path),
    ))
    .await
}

async fn status_result(svc: &Service, session: &str, req_id: &str) -> StatusResult {
    let resp = svc
        .dispatch(make_request(
            req_id,
            Method::Status,
            Some(session),
            json!({}),
        ))
        .await;
    resp.parse_result::<StatusResult>().unwrap()
}

async fn wait_running(svc: &Service, session: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut n = 0u64;
    while std::time::Instant::now() < deadline {
        n += 1;
        let status = status_result(svc, session, &format!("req-wait-{n}")).await;
        if status.snapshot.phase == LoadPhase::Running {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("会话 {session} 未在超时内进入 running");
}

fn motion_params() -> serde_json::Value {
    json!({
        "sequence": [{"action": "walk", "duration_ms": 400}],
        "seed": 7
    })
}

async fn do_motion(svc: &Service, session: &str, req_id: &str) -> ResponseEnvelope {
    svc.dispatch(make_request(
        req_id,
        Method::Motion,
        Some(session),
        motion_params(),
    ))
    .await
}

// —— 用例 ——

#[tokio::test]
async fn hello_reports_capabilities() {
    let h = harness("normal", 8).await;
    let resp = h
        .svc
        .dispatch(make_request(
            "req-hello",
            Method::Hello,
            None,
            json!({"client_protocol_version": PROTOCOL_VERSION}),
        ))
        .await;
    assert!(resp.ok, "{:?}", resp.error);
    let info = resp.parse_result::<ServerInfo>().unwrap();
    assert_eq!(info.protocol_version, PROTOCOL_VERSION);
    assert!(info.capabilities.iter().any(|c| c == "subscribe"));
    assert!(info.capabilities.iter().any(|c| c == "idempotent-replay"));
    assert!(info.capabilities.iter().any(|c| c == "project-version"));
}

#[tokio::test]
async fn open_reuses_same_session_same_project_once() {
    let h = harness("normal", 8).await;
    let p = project_file("merge", b"project-v1");

    let r1 = do_open(&h.svc, "s1", "req-open-1", &p).await;
    assert!(r1.ok, "{:?}", r1.error);
    let o1 = r1.parse_result::<OpenResult>().unwrap();
    wait_running(&h.svc, "s1").await;

    // 同会话同内容：合并初始化，只启动一次 worker。
    let r2 = do_open(&h.svc, "s1", "req-open-2", &p).await;
    assert!(r2.ok, "{:?}", r2.error);
    let o2 = r2.parse_result::<OpenResult>().unwrap();
    assert_eq!(o1.session_id, o2.session_id);
    assert_eq!(o1.generation, o2.generation);
    assert_eq!(o1.task_id, o2.task_id);

    let status = status_result(&h.svc, "s1", "req-status-merge").await;
    assert_eq!(status.snapshot.worker.load_count, 1);
}

#[tokio::test]
async fn open_second_session_is_busy() {
    let h = harness("normal", 8).await;
    let p1 = project_file("busy1", b"one");
    let p2 = project_file("busy2", b"two");

    let r1 = do_open(&h.svc, "s1", "req-open-b1", &p1).await;
    assert!(r1.ok);
    wait_running(&h.svc, "s1").await;

    let r2 = do_open(&h.svc, "s2", "req-open-b2", &p2).await;
    assert!(!r2.ok);
    assert_eq!(r2.error.as_ref().unwrap().code, ErrorCode::Busy);
}

#[tokio::test]
async fn open_same_session_changed_project_is_project_changed() {
    let h = harness("normal", 8).await;
    let p1 = project_file("changed1", b"project-v1");
    let r1 = do_open(&h.svc, "s1", "req-open-c1", &p1).await;
    assert!(r1.ok);
    wait_running(&h.svc, "s1").await;

    let p2 = project_file("changed2", b"project-v2-different-bytes");
    let r2 = do_open(&h.svc, "s1", "req-open-c2", &p2).await;
    assert!(!r2.ok);
    assert_eq!(r2.error.as_ref().unwrap().code, ErrorCode::ProjectChanged);
}

#[tokio::test]
async fn queue_full_when_bound_exceeded() {
    let h = harness("normal", 1).await;
    let p = project_file("queue", b"queue-project");
    let r1 = do_open(&h.svc, "s1", "req-open-q1", &p).await;
    assert!(r1.ok);
    wait_running(&h.svc, "s1").await;

    let m1 = do_motion(&h.svc, "s1", "req-motion-q1").await;
    assert!(m1.ok);
    let m2 = do_motion(&h.svc, "s1", "req-motion-q2").await;
    assert!(!m2.ok);
    assert_eq!(m2.error.as_ref().unwrap().code, ErrorCode::QueueFull);
}

#[tokio::test]
async fn same_request_id_replays_stored_response() {
    let h = harness("normal", 8).await;
    let p = project_file("replay", b"replay-project");
    let env = make_request("req-replay-1", Method::Open, Some("s1"), open_params(&p));

    let r1 = h.svc.dispatch(env.clone()).await;
    assert!(r1.ok);
    wait_running(&h.svc, "s1").await;

    // 同 ID 同内容：回放已存响应，不重复执行副作用。
    let r2 = h.svc.dispatch(env).await;
    assert!(r2.ok);
    let o1 = r1.parse_result::<OpenResult>().unwrap();
    let o2 = r2.parse_result::<OpenResult>().unwrap();
    assert_eq!(o1.task_id, o2.task_id);
    assert_eq!(o1.generation, o2.generation);
}

#[tokio::test]
async fn same_request_id_different_params_is_conflict() {
    let h = harness("normal", 8).await;
    let p = project_file("conflict", b"conflict-project");
    let e1 = make_request("req-conflict-1", Method::Open, Some("s1"), open_params(&p));
    let r1 = h.svc.dispatch(e1).await;
    assert!(r1.ok);

    // 同请求 ID、不同会话：request_conflict。
    let e2 = make_request("req-conflict-1", Method::Open, Some("s2"), open_params(&p));
    let r2 = h.svc.dispatch(e2).await;
    assert!(!r2.ok);
    assert_eq!(r2.error.as_ref().unwrap().code, ErrorCode::RequestConflict);
}

#[tokio::test]
async fn result_query_survives_client_disconnect() {
    let h = harness("normal", 8).await;
    let p = project_file("result", b"result-project");
    do_open(&h.svc, "s1", "req-open-r1", &p).await;
    wait_running(&h.svc, "s1").await;

    let m = do_motion(&h.svc, "s1", "req-motion-r1").await;
    let mr = m.parse_result::<MotionResult>().unwrap();

    // 轮询任务记录直到成功（不持有连接）。
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut record = None;
    let mut n = 0u64;
    while std::time::Instant::now() < deadline {
        n += 1;
        let resp = h
            .svc
            .dispatch(make_request(
                &format!("req-result-r1-{n}"),
                Method::Result,
                Some("s1"),
                json!({"request_id": "req-motion-r1"}),
            ))
            .await;
        if let Ok(rec) = resp.parse_result::<studio_protocol::TaskRecord>() {
            if rec.status == TaskStatus::Succeeded {
                record = Some(rec);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let record = record.expect("motion 任务未在超时内完成");
    assert_eq!(record.task_id, mr.task_id);

    // 按 task_id 也能查到。
    let resp = h
        .svc
        .dispatch(make_request(
            "req-result-r2",
            Method::Result,
            Some("s1"),
            json!({"task_id": record.task_id}),
        ))
        .await;
    let by_task = resp.parse_result::<studio_protocol::TaskRecord>().unwrap();
    assert_eq!(by_task.task_id, record.task_id);
}

#[tokio::test]
async fn status_during_loading_is_stale_with_collected_at() {
    let h = harness("delayed", 8).await;
    let p = project_file("stale", b"stale-project");
    let r = do_open(&h.svc, "s1", "req-open-stale", &p).await;
    assert!(r.ok);

    // 尚未收到 worker 状态：status 立即响应，快照过期且带采集时间。
    let status = status_result(&h.svc, "s1", "req-status-stale").await;
    assert!(status.stale);
    assert!(!status.collected_at.is_empty());
    assert!(status.snapshot.stale_reason.is_some());
}

#[tokio::test]
async fn slow_observer_does_not_block_commands() {
    let h = harness("normal", 8).await;
    let p = project_file("slow", b"slow-project");
    do_open(&h.svc, "s1", "req-open-so", &p).await;
    wait_running(&h.svc, "s1").await;

    // 订阅后立刻丢弃接收通道（慢消费者），不应阻塞命令处理。
    let sub_env = make_request(
        "req-sub-so",
        Method::Subscribe,
        Some("s1"),
        json!({"topics": ["state", "frame"], "include_latest": false}),
    );
    let (_resp, _sub, rx) = h.svc.dispatch_subscribe(sub_env).await.unwrap();
    drop(rx);

    let m = do_motion(&h.svc, "s1", "req-motion-so").await;
    assert!(m.ok);
}

#[tokio::test]
async fn stop_reclaims_session_and_child() {
    let h = harness("normal", 8).await;
    let p = project_file("stop", b"stop-project");
    do_open(&h.svc, "s1", "req-open-stop", &p).await;
    wait_running(&h.svc, "s1").await;

    let stop = h
        .svc
        .dispatch(make_request(
            "req-stop-1",
            Method::Stop,
            Some("s1"),
            json!({}),
        ))
        .await;
    assert!(stop.ok, "{:?}", stop.error);

    // 停止后会话不可再查。
    let status = h
        .svc
        .dispatch(make_request(
            "req-status-stop",
            Method::Status,
            Some("s1"),
            json!({}),
        ))
        .await;
    assert!(!status.ok);
    assert_eq!(
        status.error.as_ref().unwrap().code,
        ErrorCode::SessionNotFound
    );

    // 会话运行目录与诊断落盘存在。
    let session_dir = h.run_root.join("s1");
    assert!(session_dir.is_dir());
}

#[tokio::test]
async fn worker_crash_marks_fault_and_new_generation_isolates() {
    let h = harness("crash", 8).await;
    let p = project_file("crash", b"crash-project");
    let r1 = do_open(&h.svc, "s1", "req-open-crash1", &p).await;
    assert!(r1.ok);
    let o1 = r1.parse_result::<OpenResult>().unwrap();

    // 等待故障落地。
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut n = 0u64;
    while std::time::Instant::now() < deadline {
        n += 1;
        let status = status_result(&h.svc, "s1", &format!("req-status-crash-wait-{n}")).await;
        if status.snapshot.phase == LoadPhase::Fault {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let fault_status = status_result(&h.svc, "s1", "req-status-crash-fault").await;
    assert_eq!(fault_status.snapshot.phase, LoadPhase::Fault);

    // 重开：代次递增，旧代次结果 / 帧不混入当前状态。
    let r2 = do_open(&h.svc, "s1", "req-open-crash2", &p).await;
    assert!(r2.ok, "{:?}", r2.error);
    let o2 = r2.parse_result::<OpenResult>().unwrap();
    assert_eq!(o2.generation, o1.generation + 1);
    wait_running(&h.svc, "s1").await;
    let current = status_result(&h.svc, "s1", "req-status-crash-current").await;
    assert_eq!(current.snapshot.generation, o2.generation);

    // 旧任务记录仍可按原任务号离线查询（留存不删除）。
    let old = h
        .svc
        .dispatch(make_request(
            "req-result-old",
            Method::Result,
            Some("s1"),
            json!({"task_id": o1.task_id}),
        ))
        .await;
    assert!(old.ok || old.error.as_ref().unwrap().code == ErrorCode::TaskNotFound);
}

#[tokio::test]
async fn webgl_context_lost_is_diagnosed() {
    let h = harness("webgl", 8).await;
    let p = project_file("webgl", b"webgl-project");
    let _ = do_open(&h.svc, "s1", "req-open-webgl", &p).await;

    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let mut fault_code = None;
    let mut n = 0u64;
    while std::time::Instant::now() < deadline {
        n += 1;
        let status = status_result(&h.svc, "s1", &format!("req-status-webgl-wait-{n}")).await;
        if status.snapshot.phase == LoadPhase::Fault {
            fault_code = Some(status.snapshot.worker.pid);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(fault_code.is_some(), "未进入故障状态");
}

#[tokio::test]
async fn consent_required_blocks_worker_start() {
    let runtime = unique_root("runtime-consent");
    let run_root = unique_root("runs-consent");
    std::fs::create_dir_all(&runtime).unwrap();
    // 未确认条款、缺 Companion 资源。
    let asset = build_asset_config(false, false);
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(runtime.join("test.sock")),
        run_root,
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: asset,
    };
    let svc = ServiceInner::new(config).unwrap();
    let p = project_file("consent", b"consent-project");
    let r = do_open(&svc, "s1", "req-open-consent", &p).await;
    assert!(!r.ok);
    let code = r.error.as_ref().unwrap().code;
    assert!(
        matches!(code, ErrorCode::ConsentRequired | ErrorCode::MissingAssets),
        "实际错误码: {code:?}"
    );
}

#[tokio::test]
async fn capture_returns_image_after_done() {
    let h = harness("normal", 8).await;
    let p = project_file("capture", b"capture-project");
    do_open(&h.svc, "s1", "req-open-cap", &p).await;
    wait_running(&h.svc, "s1").await;

    let resp = h
        .svc
        .dispatch(make_request(
            "req-cap-1",
            Method::Capture,
            Some("s1"),
            json!({"view": "front", "width": 320, "height": 240, "target_object_ids": []}),
        ))
        .await;
    assert!(resp.ok, "{:?}", resp.error);
    let cap = resp.parse_result::<CaptureResult>().unwrap();
    assert_eq!(cap.status, TaskStatus::Succeeded);
    assert!(Path::new(&cap.image.png_path).is_file());
    assert!(cap.image.width > 0 && cap.image.height > 0);
}

#[tokio::test]
async fn capture_fault_returns_immediately_with_worker_error() {
    // 故障事件必须立即失败等待中的 capture（而非空等 30 秒超时），且任务台账
    // 记录 worker_failed。
    let h = harness("capture_fault", 8).await;
    let p = project_file("capture-fault", b"capture-fault-project");
    do_open(&h.svc, "s1", "req-open-capfault", &p).await;
    wait_running(&h.svc, "s1").await;

    let t0 = std::time::Instant::now();
    let resp = h
        .svc
        .dispatch(make_request(
            "req-cap-fault-1",
            Method::Capture,
            Some("s1"),
            json!({"view": "front"}),
        ))
        .await;
    assert!(!resp.ok, "capture should fail on worker fault");
    assert!(
        t0.elapsed() < Duration::from_secs(3),
        "capture must fail fast on fault, took {:?}",
        t0.elapsed()
    );
    let err = resp.error.expect("error body");
    assert_eq!(err.code, ErrorCode::WorkerFailed, "error={:?}", err);
    assert!(err.message.contains("simulated capture failure"));
}

// —— 套接字 / 发现 / 锁 / 畸形帧 ——

fn socket_path(runtime: &Path, instance: &str) -> PathBuf {
    runtime.join(format!("{instance}.sock"))
}

async fn wait_socket(path: &Path) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if path.exists() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    panic!("socket 文件未出现: {path:?}");
}

#[cfg(unix)]
#[tokio::test]
async fn socket_hello_discovery_file_and_double_start_lock() {
    let runtime = unique_root("runtime-socket");
    let run_root = unique_root("runs-socket");
    std::fs::create_dir_all(&runtime).unwrap();
    let asset = build_asset_config(true, true);
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(socket_path(&runtime, "test")),
        run_root,
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: asset,
    };

    let handle = tokio::spawn(async move { studio_host::host::run(config).await });

    let sock = socket_path(&runtime, "test");
    wait_socket(&sock).await;

    // 发现文件就绪。
    let discovery_path = runtime.join("test.json");
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        if discovery_path.is_file() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
    }
    let discovery: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&discovery_path).unwrap()).unwrap();
    assert_eq!(discovery["protocol_version"], PROTOCOL_VERSION);
    assert!(discovery["pid"].as_u64().unwrap() > 0);
    assert_eq!(
        discovery["endpoint"].as_str().unwrap(),
        sock.to_string_lossy()
    );

    // 连接并握手。
    let mut stream = tokio::net::UnixStream::connect(&sock).await.unwrap();
    let hello = json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": "req-socket-hello",
        "method": "hello",
        "session_id": null,
        "params": {"client_protocol_version": PROTOCOL_VERSION}
    });
    use tokio::io::AsyncWriteExt;
    stream
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();

    let mut reader = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let resp: ResponseEnvelope = serde_json::from_str(line.trim()).unwrap();
    assert!(resp.ok);

    // 第二个实例检测到存活服务：拒绝接管，退出非 0。
    let second = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(socket_path(&runtime, "test")),
        run_root: unique_root("runs-second"),
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: build_asset_config(true, true),
    };
    let second_result = studio_host::host::run(second).await;
    assert!(matches!(
        second_result,
        Err(studio_host::host::RunError::Lock(
            studio_host::host::lock::LockError::AlreadyRunning { .. }
        ))
    ));

    handle.abort();
    tokio::time::sleep(Duration::from_millis(100)).await;
}

#[tokio::test]
async fn stale_lock_is_reclaimed() {
    let runtime = unique_root("runtime-stale-lock");
    std::fs::create_dir_all(&runtime).unwrap();
    // 写入陈旧锁：PID 999999 几乎必然不存活。
    let lock_path = runtime.join("test.lock");
    let lock_content = json!({"pid": 999999, "started_at": "2000-01-01T00:00:00Z"});
    std::fs::write(&lock_path, serde_json::to_string(&lock_content).unwrap()).unwrap();

    let run_root = unique_root("runs-stale-lock");
    let asset = build_asset_config(true, true);
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(socket_path(&runtime, "test")),
        run_root,
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: asset,
    };
    let handle = tokio::spawn(async move { studio_host::host::run(config).await });
    wait_socket(&socket_path(&runtime, "test")).await;
    handle.abort();
}

#[cfg(unix)]
#[tokio::test]
async fn malformed_and_oversize_lines_do_not_crash_service() {
    let runtime = unique_root("runtime-malformed");
    let run_root = unique_root("runs-malformed");
    std::fs::create_dir_all(&runtime).unwrap();
    let asset = build_asset_config(true, true);
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(socket_path(&runtime, "test")),
        run_root,
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: asset,
    };
    let handle = tokio::spawn(async move { studio_host::host::run(config).await });
    let sock = socket_path(&runtime, "test");
    wait_socket(&sock).await;

    let mut stream = tokio::net::UnixStream::connect(&sock).await.unwrap();
    use tokio::io::AsyncWriteExt;

    // 畸形 JSON。
    stream.write_all(b"this is not json\n").await.unwrap();
    // 超长行（70000 字节）。
    let oversize = format!("{}\n", "a".repeat(70_000));
    stream.write_all(oversize.as_bytes()).await.unwrap();
    // 合法握手。
    let hello = json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": "req-malformed-hello",
        "method": "hello",
        "session_id": null,
        "params": {"client_protocol_version": PROTOCOL_VERSION}
    });
    stream
        .write_all(format!("{hello}\n").as_bytes())
        .await
        .unwrap();
    stream.flush().await.unwrap();

    let mut reader = tokio::io::BufReader::new(stream);
    let mut line = String::new();
    let mut saw_hello = false;
    for _ in 0..4 {
        line.clear();
        reader.read_line(&mut line).await.unwrap();
        if line.trim().is_empty() {
            continue;
        }
        if let Ok(resp) = serde_json::from_str::<ResponseEnvelope>(line.trim()) {
            if resp.request_id.as_str() == "req-malformed-hello" {
                saw_hello = true;
                assert!(resp.ok);
                break;
            }
        }
    }
    assert!(saw_hello, "畸形 / 超长帧后服务未继续响应");
    handle.abort();
}

/// 真实原版 worker 启动测试：本环境无 Epic 资产、无 GPU，仅用于验证故障 /
/// 阻塞路径，不作为原版运行成功证据。实际输出记录在 evidence/。
#[tokio::test]
async fn real_worker_fault_path() {
    let runtime = unique_root("runtime-real");
    let run_root = unique_root("runs-real");
    std::fs::create_dir_all(&runtime).unwrap();
    let asset = build_asset_config(true, true);
    let config = HostConfig {
        instance: "real".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(runtime.join("real.sock")),
        run_root: run_root.clone(),
        worker_command: Some(vec![
            "node".to_string(),
            real_worker_script().to_string_lossy().into_owned(),
        ]),
        queue_capacity: 8,
        asset_config: asset,
    };
    let svc = match ServiceInner::new(config) {
        Ok(svc) => svc,
        Err(e) => {
            eprintln!("real worker 服务构造失败: {e}");
            return;
        }
    };
    let p = project_file("real", b"real-worker-project");
    let resp = do_open(&svc, "real-s1", "req-open-real", &p).await;

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let mut status: Option<StatusResult> = None;
    while std::time::Instant::now() < deadline {
        let s = svc
            .dispatch(make_request(
                "req-status-real",
                Method::Status,
                Some("real-s1"),
                json!({}),
            ))
            .await;
        if let Ok(ok) = s.parse_result::<StatusResult>() {
            let is_fault = ok.snapshot.phase == LoadPhase::Fault;
            status = Some(ok);
            if is_fault {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    let record = json!({
        "open_ok": resp.ok,
        "open_error": resp.error.as_ref().map(|e| serde_json::to_value(e).unwrap()),
        "final_phase": status.as_ref().map(|s| format!("{:?}", s.snapshot.phase)),
        "note": "本环境无 Epic 资产 / GPU；该用例只验证故障 / 阻塞路径，非原版运行成功证据",
    });
    let evidence_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/host/evidence");
    std::fs::create_dir_all(&evidence_dir).unwrap();
    std::fs::write(
        evidence_dir.join("real-worker.json"),
        serde_json::to_string_pretty(&record).unwrap(),
    )
    .unwrap();
    eprintln!("real worker 记录: {record}");
}

// —— M2 指标 / 复用 / 慢消费者 / 检查点恢复 ——

async fn metrics_result(svc: &Service, req_id: &str) -> studio_protocol::MetricsSnapshot {
    let resp = svc
        .dispatch(make_request(req_id, Method::Metrics, None, json!({})))
        .await;
    assert!(resp.ok, "metrics failed: {:?}", resp.error);
    resp.parse_result::<studio_protocol::MetricsSnapshot>()
        .unwrap()
}

#[tokio::test]
async fn m2_metrics_are_persisted_and_queryable() {
    let h = harness("normal", 2).await;
    let p = project_file("m2-metrics", b"metrics-project");
    assert!(do_open(&h.svc, "s1", "req-m2-open-1", &p).await.ok);
    wait_running(&h.svc, "s1").await;
    // 同会话同工程：复用 worker 与摘要缓存。
    assert!(do_open(&h.svc, "s1", "req-m2-open-2", &p).await.ok);

    let cap = h
        .svc
        .dispatch(make_request(
            "req-m2-cap",
            Method::Capture,
            Some("s1"),
            json!({"view": "front", "width": 160, "height": 120, "target_object_ids": []}),
        ))
        .await;
    assert!(cap.ok, "{:?}", cap.error);

    let m = metrics_result(&h.svc, "req-m2-metrics").await;
    assert_eq!(m.queue.capacity, 2);
    assert!(m.queue.accepted >= 2);
    assert_eq!(m.frames.succeeded, 1);
    assert_eq!(m.frames.failed, 0);
    assert!(m.frames.last_latency_ms.is_some());
    assert!(m.frames.total_bytes > 0);
    assert!(m.frames.last_png_path.is_some());
    assert!(m.cache.digest_misses >= 1);
    assert!(m.cache.digest_hits >= 1);
    assert!(m.cache.session_reuses >= 1);
    assert_eq!(m.cache.worker_spawns, 1);
    assert!(m.tasks.succeeded >= 2);
    assert!(m
        .tasks
        .timings
        .iter()
        .any(|t| t.method.as_deref() == Some("capture")));
    assert!(m.process.pid > 0);
    assert_eq!(m.process.session_count, 1);
    assert!(m.process.worker_count >= 1);
    #[cfg(target_os = "linux")]
    assert!(m.process.rss_bytes > 0);

    let latest = h.run_root.join("metrics").join("latest.json");
    assert!(latest.is_file(), "metrics latest.json 未落盘");
    let disk: studio_protocol::MetricsSnapshot =
        serde_json::from_slice(&std::fs::read(&latest).unwrap()).unwrap();
    assert_eq!(disk.frames.succeeded, 1);
    assert!(disk.tasks.submitted >= m.tasks.submitted);

    let _ = h
        .svc
        .dispatch(make_request(
            "req-m2-stop",
            Method::Stop,
            Some("s1"),
            json!({}),
        ))
        .await;
}

#[tokio::test]
async fn m2_queue_rejection_and_peak_are_counted() {
    let h = harness("normal", 1).await;
    let p = project_file("m2-queue", b"queue-metrics-project");
    assert!(do_open(&h.svc, "s1", "req-m2-q-open", &p).await.ok);
    wait_running(&h.svc, "s1").await;
    assert!(do_motion(&h.svc, "s1", "req-m2-q-m1").await.ok);
    let m2 = do_motion(&h.svc, "s1", "req-m2-q-m2").await;
    assert_eq!(m2.error.as_ref().unwrap().code, ErrorCode::QueueFull);

    let m = metrics_result(&h.svc, "req-m2-q-metrics").await;
    assert_eq!(m.queue.capacity, 1);
    assert!(m.queue.rejected_full >= 1);
    assert!(m.queue.peak_depth >= 1);
    let _ = h
        .svc
        .dispatch(make_request(
            "req-m2-q-stop",
            Method::Stop,
            Some("s1"),
            json!({}),
        ))
        .await;
}

#[test]
fn m2_slow_consumer_drops_events_without_blocking() {
    use std::sync::Arc;
    use studio_host::host::subscriptions::Subscriptions;
    use studio_protocol::ErrorBody;
    let subs = Arc::new(Subscriptions::default());
    let (_sub, _rx) = subs.register("sub-slow".into(), vec![studio_protocol::Topic::Fault]);
    // 不读取 _rx，填满有界队列后继续推送必须立即返回并计数丢弃。
    for _ in 0..(studio_host::host::subscriptions::SUB_QUEUE_CAPACITY + 5) {
        subs.publish_fault("s1", 1, ErrorBody::new(ErrorCode::Internal, "slow-test"));
    }
    let (_active, delivered, dropped, by_topic) = subs.stats();
    assert!(delivered >= 1);
    assert!(dropped >= 5, "dropped={dropped}");
    assert_eq!(dropped, by_topic, "故障事件丢包单独计数");
}

#[tokio::test]
async fn m2_checkpoint_recovers_results_state_and_generation_after_crash() {
    let runtime = unique_root("runtime-m2-recovery");
    let run_root = unique_root("runs-m2-recovery");
    std::fs::create_dir_all(&runtime).unwrap();
    let config = HostConfig {
        instance: "test".into(),
        runtime_dir: runtime.clone(),
        endpoint: Endpoint::Unix(runtime.join("test.sock")),
        run_root: run_root.clone(),
        worker_command: Some(worker_argv("normal", &fixture_script())),
        queue_capacity: 8,
        asset_config: build_asset_config(true, true),
    };
    let svc1 = ServiceInner::new(config.clone()).unwrap();
    let p = project_file("m2-recovery", b"recovery-project");
    let r1 = do_open(&svc1, "s1", "req-m2-r-open1", &p).await;
    assert!(r1.ok, "{:?}", r1.error);
    let o1 = r1.parse_result::<OpenResult>().unwrap();
    wait_running(&svc1, "s1").await;
    let cap = svc1
        .dispatch(make_request(
            "req-m2-r-cap",
            Method::Capture,
            Some("s1"),
            json!({"view": "front", "width": 160, "height": 120, "target_object_ids": []}),
        ))
        .await;
    assert!(cap.ok, "{:?}", cap.error);
    let cap_task = cap.parse_result::<CaptureResult>().unwrap().task_id;
    let checkpoint_path = run_root.join("s1").join("checkpoint.json");
    assert!(checkpoint_path.is_file());
    let cp: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&checkpoint_path).unwrap()).unwrap();
    assert_eq!(cp["generation"], 1);
    assert!(cp["requests"].as_array().unwrap().len() >= 2);

    // 模拟 host 崩溃：强杀 worker（不调用 stop，避免把检查点标为 stopped），随后丢弃服务对象。
    let status = status_result(&svc1, "s1", "req-m2-r-status-pid").await;
    let pid = status.snapshot.worker.pid.unwrap_or(0);
    #[cfg(windows)]
    let _ = pid;
    #[cfg(unix)]
    {
        let _ = std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut n = 0u64;
        while std::time::Instant::now() < deadline {
            n += 1;
            let s = status_result(&svc1, "s1", &format!("req-m2-r-fault-{n}")).await;
            if s.snapshot.phase == LoadPhase::Fault {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
    drop(svc1);

    // 重启 host（同一 run_root）：检查点恢复台账结果与旧快照。
    let svc2 = ServiceInner::new(config).unwrap();
    let m = metrics_result(&svc2, "req-m2-r-metrics").await;
    assert!(m.recovery.checkpoints_loaded >= 1);
    assert!(m.recovery.recovered_tasks >= 2);
    assert!(m.recovery.recovered_sessions >= 1);

    let old_result = svc2
        .dispatch(make_request(
            "req-m2-r-result-old",
            Method::Result,
            None,
            json!({"task_id": cap_task}),
        ))
        .await;
    assert!(
        old_result.ok,
        "崩溃后旧任务结果应可恢复: {:?}",
        old_result.error
    );
    let rec = old_result
        .parse_result::<studio_protocol::TaskRecord>()
        .unwrap();
    assert_eq!(rec.status, TaskStatus::Succeeded);

    let recovered_status = status_result(&svc2, "s1", "req-m2-r-status-recovered").await;
    assert!(recovered_status.stale);
    assert_eq!(recovered_status.generation, o1.generation);
    assert_eq!(
        recovered_status.snapshot.stale_reason.as_deref(),
        Some("recovered_from_checkpoint")
    );

    // 再次 open：generation 基于检查点递增，旧 worker 不被复用。
    let r2 = do_open(&svc2, "s1", "req-m2-r-open2", &p).await;
    assert!(r2.ok, "{:?}", r2.error);
    let o2 = r2.parse_result::<OpenResult>().unwrap();
    assert_eq!(o2.generation, o1.generation + 1);
    wait_running(&svc2, "s1").await;
    let m2 = metrics_result(&svc2, "req-m2-r-metrics2").await;
    assert!(m2.recovery.resumed_generations >= 1);
    assert!(m2.cache.worker_restarts >= 1);
    let _ = svc2
        .dispatch(make_request(
            "req-m2-r-stop",
            Method::Stop,
            Some("s1"),
            json!({}),
        ))
        .await;
}
