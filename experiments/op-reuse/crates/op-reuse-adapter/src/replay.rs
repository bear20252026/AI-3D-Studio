//! 适配层回放：读取 M1-01 协议样例，在内存登记表里验证
//! 状态查询、同 ID 同内容幂等回放、同 ID 不同内容冲突、断线按原 ID 查询。
//!
//! 这些语义来自 Studio 原生协议（PROTOCOL.md §5/§12），与上游 OP Studio 无关；
//! 这里只验证适配层边界：不暴露 .op 文档类型 / UI 类型 / GUI 线程 / 编辑器进程。

use crate::protocol::Registry;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// 向上查找 `tests/contracts/samples` 目录。
fn locate_samples_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("STUDIO_SAMPLES_DIR") {
        let p = PathBuf::from(dir);
        if p.is_dir() {
            return Some(p);
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    for _ in 0..8 {
        let candidate = dir.join("tests/contracts/samples");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if !dir.pop() {
            break;
        }
    }
    None
}

fn read_sample(dir: Option<&Path>, rel: &str) -> Option<Value> {
    let dir = dir?;
    let path = dir.join(rel);
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<Value>(&text).ok()
}

/// 构造一条合成 motion 信封（样例缺失时兜底）。
fn synthetic_motion() -> Value {
    json!({
        "protocol_version": 1,
        "request_id": "req-01J7MOTN0001",
        "session_id": "demo",
        "method": "motion",
        "params": {
            "sequence": [ { "action": "walk", "duration_ms": 1200, "blend_ms": 200 } ],
            "seed": 17,
            "view": "side"
        }
    })
}

fn synthetic_status() -> Value {
    json!({
        "protocol_version": 1,
        "request_id": "req-01J7STAT0001",
        "session_id": "demo",
        "method": "status",
        "params": { "include": ["state", "worker", "project", "frame"] }
    })
}

struct Scenario {
    name: String,
    passed: bool,
    detail: Value,
}

/// 运行全部回放场景，返回报告。
pub fn replay() -> Value {
    let samples = locate_samples_dir();
    let mut registry = Registry::new();
    let mut scenarios = Vec::new();

    // 1) 状态查询
    let status_env = read_sample(samples.as_deref(), "requests/status.request.json")
        .unwrap_or_else(synthetic_status);
    let status_resp = registry.submit(&status_env);
    let status_ok = status_resp.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && status_resp
            .pointer("/result/snapshot/phase")
            .and_then(|v| v.as_str())
            .is_some();
    scenarios.push(Scenario {
        name: "status_query".to_string(),
        passed: status_ok,
        detail: status_resp,
    });

    // 2) 同 ID 同内容：首次提交后原样重放，结果复用且不新增副作用。
    let motion_env = read_sample(samples.as_deref(), "requests/motion.request.json")
        .unwrap_or_else(synthetic_motion);
    let first = registry.submit(&motion_env);
    let first_effects = registry.side_effects();
    let first_task = first.get("result").and_then(|r| r.get("task_id")).cloned();
    let replay = registry.submit(&motion_env);
    let replay_effects = registry.side_effects();
    let replay_ok = replay.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && replay.get("result").and_then(|r| r.get("replayed")).and_then(|v| v.as_bool()) == Some(true)
        && replay_effects == first_effects
        && replay.get("result").and_then(|r| r.get("task_id")) == first_task.as_ref();
    scenarios.push(Scenario {
        name: "idempotent_replay_same_id_same_content".to_string(),
        passed: replay_ok,
        detail: json!({ "first": first, "replay": replay, "side_effects_before": first_effects, "side_effects_after": replay_effects }),
    });

    // 3) 同 ID 不同内容：改参数 → request_conflict。
    let mut conflict_env = motion_env.clone();
    if let Some(params) = conflict_env.get_mut("params") {
        params["seed"] = json!(999);
        if let Some(seq) = params.get_mut("sequence").and_then(|s| s.as_array_mut()) {
            if let Some(first_step) = seq.first_mut() {
                first_step["action"] = json!("run");
            }
        }
    }
    let conflict_resp = registry.submit(&conflict_env);
    let conflict_ok = conflict_resp.get("ok").and_then(|v| v.as_bool()) == Some(false)
        && conflict_resp
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_str())
            == Some("request_conflict");
    scenarios.push(Scenario {
        name: "conflict_same_id_different_content".to_string(),
        passed: conflict_ok,
        detail: conflict_resp,
    });

    // 4) 断线后按原 request_id 查询留存结果。
    let lookup_id = motion_env.get("request_id").and_then(|v| v.as_str()).unwrap_or("");
    let lookup = registry.lookup(Some(lookup_id), None);
    let lookup_ok = lookup.get("ok").and_then(|v| v.as_bool()) == Some(true)
        && lookup.get("result").and_then(|r| r.get("task_id")).is_some();
    scenarios.push(Scenario {
        name: "reconnect_lookup_by_request_id".to_string(),
        passed: lookup_ok,
        detail: lookup,
    });

    let all_passed = scenarios.iter().all(|s| s.passed);
    json!({
        "samples_dir": samples.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "samples_loaded": samples.is_some(),
        "side_effects_total": registry.side_effects(),
        "all_passed": all_passed,
        "scenarios": scenarios.into_iter().map(|s| json!({
            "name": s.name,
            "passed": s.passed,
            "detail": s.detail,
        })).collect::<Value>(),
    })
}
