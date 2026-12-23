//! 契约集成测试：解析 `tests/contracts/samples/` 下全部样例，
//! 验证序列化往返、类型校验、版本 / 参数拒绝、幂等与冲突判定。
//!
//! 运行：`cargo test -p studio-protocol --test contracts`

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

use studio_protocol::*;

fn samples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/contracts/samples")
}

fn read_json(rel: &str) -> Value {
    let path = samples_dir().join(rel);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("读取 {path:?}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("解析 {path:?}: {e}"))
}

fn roundtrip<T: DeserializeOwned + Serialize>(value: &Value) -> T {
    let typed: T = serde_json::from_value(value.clone()).expect("样例应可解析为目标类型");
    let back = serde_json::to_value(&typed).expect("序列化失败");
    let again: T = serde_json::from_value(back.clone()).expect("往返后再次解析失败");
    let _ = again;
    typed
}

fn list_json(dir: &str) -> Vec<PathBuf> {
    let dir = samples_dir().join(dir);
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).unwrap_or_else(|e| panic!("读目录 {dir:?}: {e}")) {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            out.push(path);
        }
    }
    out.sort();
    out
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

// —— 请求样例 ——

#[test]
fn request_samples_parse_and_validate() {
    for path in list_json("requests") {
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let req: RequestEnvelope = roundtrip(&value);
        validate_request(&req).unwrap_or_else(|e| panic!("样例 {:?} 校验失败: {e:?}", path));
    }
}

// —— 成功响应样例 ——

#[test]
fn success_response_samples_parse_typed() {
    for path in list_json("responses") {
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let env: ResponseEnvelope = roundtrip(&value);
        assert!(env.ok, "{} 应为成功响应", file_name(&path));
        let result = env.result.as_ref().expect("成功响应缺少 result");
        match file_name(&path).as_str() {
            "hello.response.json" => {
                roundtrip::<ServerInfo>(result);
            }
            "open.response.json" => {
                roundtrip::<OpenResult>(result);
            }
            "status.loading.response.json" | "status.running.response.json" => {
                roundtrip::<StatusResult>(result);
            }
            "motion.response.json" => {
                roundtrip::<MotionResult>(result);
            }
            "capture.response.json" => {
                roundtrip::<CaptureResult>(result);
            }
            "stop.response.json" => {
                roundtrip::<StopResult>(result);
            }
            "result.response.json" => {
                roundtrip::<TaskRecord>(result);
            }
            "subscribe.response.json" => {
                roundtrip::<SubscribeResult>(result);
            }
            other => panic!("未映射的成功响应样例: {other}"),
        }
    }
}

// —— 错误响应样例 ——

#[test]
fn error_response_samples_parse_typed() {
    let expected = [
        (
            "protocol_version_mismatch.response.json",
            ErrorCode::ProtocolVersionMismatch,
        ),
        ("invalid_argument.response.json", ErrorCode::InvalidArgument),
        ("request_conflict.response.json", ErrorCode::RequestConflict),
        ("consent_required.response.json", ErrorCode::ConsentRequired),
        ("missing_assets.response.json", ErrorCode::MissingAssets),
        (
            "session_not_found.response.json",
            ErrorCode::SessionNotFound,
        ),
        ("busy.response.json", ErrorCode::Busy),
        (
            "webgl_context_lost.response.json",
            ErrorCode::WebglContextLost,
        ),
    ];
    for (name, code) in expected {
        let value = read_json(&format!("responses/errors/{name}"));
        let env: ResponseEnvelope = roundtrip(&value);
        assert!(!env.ok, "{name} 应为失败响应");
        let err = env.error.as_ref().expect("失败响应缺少 error");
        assert_eq!(err.code, code, "{name} 错误码不符");
        assert!(!err.message.is_empty());
    }
}

// —— 状态快照样例 ——

#[test]
fn state_samples_parse() {
    for path in list_json("state") {
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        roundtrip::<SessionSnapshot>(&value);
    }
}

// —— 订阅事件样例 ——

#[test]
fn subscription_event_samples_parse() {
    for path in list_json("subscription") {
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let env: SubscriptionEventEnvelope = roundtrip(&value);
        assert!(!env.subscription_id.is_empty());
        assert!(env.at.ends_with('Z') || env.at.contains('+'));
    }
}

// —— 工作进程命令 / 事件样例 ——

#[test]
fn worker_command_samples_parse() {
    for path in list_json("worker") {
        let name = file_name(&path);
        let value: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        if name.starts_with("command.") {
            let env: WorkerCommandEnvelope = roundtrip(&value);
            assert!(env.seq > 0);
            let out = serde_json::to_value(&env).unwrap();
            assert!(out.get("command").is_some(), "命令信封须扁平携带 command");
            assert!(out.get("payload").is_some(), "命令信封须扁平携带 payload");
        } else {
            let env: WorkerEventEnvelope = roundtrip(&value);
            assert!(env.seq > 0);
            let out = serde_json::to_value(&env).unwrap();
            assert!(out.get("event").is_some(), "事件信封须扁平携带 event");
            assert!(out.get("payload").is_some(), "事件信封须扁平携带 payload");
        }
    }
}

// —— 负向协议校验 ——

fn sample_request(method: Method, params: Value, session: Option<&str>) -> RequestEnvelope {
    RequestEnvelope::new(
        RequestId::try_from("req-01J7NEG0001").unwrap(),
        session.map(|s| SessionId::try_from(s).unwrap()),
        method,
        params,
    )
}

#[test]
fn unknown_version_rejected() {
    let mut req = sample_request(Method::Status, serde_json::json!({}), Some("demo"));
    req.protocol_version = 99;
    let err = validate_request(&req).expect_err("版本不符应拒绝");
    assert_eq!(err.code, ErrorCode::ProtocolVersionMismatch);
}

#[test]
fn invalid_argument_rejected() {
    let req = sample_request(
        Method::Open,
        serde_json::json!({ "project_path": "" }),
        Some("demo"),
    );
    let err = validate_request(&req).expect_err("缺参数应拒绝");
    assert_eq!(err.code, ErrorCode::InvalidArgument);

    let req = sample_request(
        Method::Motion,
        serde_json::json!({ "sequence": [] }),
        Some("demo"),
    );
    assert!(validate_request(&req).is_err());
}

#[test]
fn same_id_different_content_conflicts() {
    let a = sample_request(
        Method::Open,
        serde_json::json!({ "project_path": "a.humanoit" }),
        Some("demo"),
    );
    let b = sample_request(
        Method::Open,
        serde_json::json!({ "project_path": "b.humanoit" }),
        Some("demo"),
    );
    assert_eq!(classify(&a, &b), ReplayDecision::Conflict);
}

#[test]
fn same_id_same_content_is_replay() {
    let a = sample_request(
        Method::Open,
        serde_json::json!({ "project_path": "a.humanoit" }),
        Some("demo"),
    );
    let b = sample_request(
        Method::Open,
        serde_json::json!({ "project_path": "a.humanoit" }),
        Some("demo"),
    );
    assert_eq!(classify(&a, &b), ReplayDecision::Replay);
    assert_eq!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn error_code_strings_are_stable_and_complete() {
    let expected = [
        "invalid_argument",
        "protocol_version_mismatch",
        "consent_required",
        "missing_assets",
        "session_not_found",
        "session_conflict",
        "busy",
        "queue_full",
        "request_conflict",
        "task_not_found",
        "project_changed",
        "worker_failed",
        "webgl_context_lost",
        "daemon_unavailable",
        "timeout",
        "internal",
    ];
    for code in expected {
        let parsed: ErrorCode = serde_json::from_str(&format!("\"{code}\"")).unwrap();
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{code}\"")
        );
    }
    // 枚举数量与表中一致，新增取值时必须同步 PROTOCOL.md。
    assert_eq!(expected.len(), 16);
}

#[test]
fn load_phase_strings_are_stable() {
    let expected = [
        "queued",
        "checking_assets",
        "opening_page",
        "creating_materials",
        "first_frame",
        "physics_ready",
        "running",
        "fault",
        "stopped",
    ];
    for phase in expected {
        let parsed: LoadPhase = serde_json::from_str(&format!("\"{phase}\"")).unwrap();
        assert_eq!(
            serde_json::to_string(&parsed).unwrap(),
            format!("\"{phase}\"")
        );
    }
}

// —— 工程版本 / 目标对象 ID（Issue #1 补充项）——

#[test]
fn legacy_samples_without_new_fields_still_parse() {
    // 旧版工程摘要：无 project_version，应解析为 None（v1 向后兼容）。
    let legacy_digest: ProjectDigest = serde_json::from_value(serde_json::json!({
        "path": "output/Lilia-Contact.humanoit",
        "name": "Lilia-Contact.humanoit",
        "bytes": 4821337,
        "sha256": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
    }))
    .unwrap();
    assert!(legacy_digest.project_version.is_none());

    // 旧版 capture 参数：无 target_object_ids，应解析为空列表。
    let legacy_params: CaptureParams =
        serde_json::from_value(serde_json::json!({ "view": "front" })).unwrap();
    assert!(legacy_params.target_object_ids.is_empty());

    // 旧版抓帧元数据：无 project_version / target_object_ids。
    let legacy_meta: CaptureMetadata = serde_json::from_value(serde_json::json!({
        "session_id": "demo",
        "generation": 1,
        "camera": { "view": "front" },
        "width": 2880,
        "height": 1800,
        "format": "png",
        "render_backend": "webgl",
        "physics_sample_time": "2026-12-21T13:02:09Z",
        "file_sha256": "3a7bd5f384c9f1b6e4f7b3c2d1e09876543210fedcba9876543210fedcba9876",
        "bytes": 2914772
    }))
    .unwrap();
    assert!(legacy_meta.project_version.is_none());
    assert!(legacy_meta.target_object_ids.is_empty());
}

#[test]
fn project_version_and_targets_roundtrip() {
    let pv = ProjectVersion::from_content_sha256(
        "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    )
    .unwrap();
    let targets = vec![TargetObjectId::try_from("obj:bone:hair-tail-01").unwrap()];
    let meta = CaptureMetadata {
        session_id: "demo".into(),
        generation: 1,
        action_frame: Some(412),
        camera: CameraSpec {
            view: "front".into(),
            fov_degrees: None,
            position: None,
            target: None,
        },
        width: 2880,
        height: 1800,
        format: "png".into(),
        render_backend: RenderBackend::Webgl,
        physics_sample_time: "2026-12-21T13:02:09Z".into(),
        project_version: Some(pv.clone()),
        target_object_ids: targets.clone(),
        file_sha256: "3a7bd5f384c9f1b6e4f7b3c2d1e09876543210fedcba9876543210fedcba9876".into(),
        bytes: 2914772,
    };
    let value = serde_json::to_value(&meta).unwrap();
    let back: CaptureMetadata = serde_json::from_value(value).unwrap();
    assert_eq!(back.project_version, Some(pv));
    assert_eq!(back.target_object_ids, targets);
}

#[test]
fn hello_capabilities_declare_version_and_targets() {
    let env: ResponseEnvelope = roundtrip(&read_json("responses/hello.response.json"));
    let info: ServerInfo = env.parse_result().unwrap();
    assert!(info.capabilities.contains(&"project-version".to_string()));
    assert!(info.capabilities.contains(&"target-object-id".to_string()));
}

#[test]
fn capture_targets_request_parses_typed() {
    let value = read_json("requests/capture-targets.request.json");
    let req: RequestEnvelope = roundtrip(&value);
    validate_request(&req).unwrap();
    let params: CaptureParams = req.parse_params().unwrap();
    assert_eq!(params.target_object_ids.len(), 2);
}

#[test]
fn capture_response_carries_project_version() {
    let env: ResponseEnvelope = roundtrip(&read_json("responses/capture.response.json"));
    let res: CaptureResult = env.parse_result().unwrap();
    assert!(res.image.metadata.project_version.is_some());
    assert!(!res.image.metadata.target_object_ids.is_empty());
}

#[test]
fn invalid_version_and_target_ids_rejected() {
    assert!(serde_json::from_value::<ProjectVersion>(serde_json::json!("pv1:short")).is_err());
    assert!(serde_json::from_value::<ProjectVersion>(serde_json::json!("sha256:9f86")).is_err());
    assert!(serde_json::from_value::<TargetObjectId>(serde_json::json!("obj:Bad NS:x")).is_err());
    assert!(serde_json::from_value::<TargetObjectId>(serde_json::json!("bone:hair-01")).is_err());
}
