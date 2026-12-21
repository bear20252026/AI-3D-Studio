//! 适配层自带的最小会话/请求登记逻辑（**不来自上游 OP Studio**）。
//!
//! 这里只复刻 M1-01 协议 §4/§6/§12 的信封、错误码与幂等/冲突语义，用于在
//! 隔离工作区里回放 `tests/contracts/samples/` 样例。正式实现由 M1-05 host
//! 与 M1-06 CLI 按 `crates/studio-protocol/` 类型完成；本模块不引入任何上游
//! 编辑器 / 文档 / UI 类型。
use serde_json::{json, Value};
use std::collections::HashMap;

/// 协议版本（PROTOCOL.md §4）。
pub const PROTOCOL_VERSION: u32 = 1;

/// 一条已留存请求的记录。
struct Record {
    fingerprint: String,
    result: Value,
    /// 是否已经“完成”（断线重连后仍可按原 request_id 取回）。
    completed: bool,
}

/// 内存请求登记表：request_id → 记录。
pub struct Registry {
    by_id: HashMap<String, Record>,
    /// 已执行的有副作用动作计数（用于证明重复请求不会再次产生副作用）。
    side_effects: u32,
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

impl Registry {
    pub fn new() -> Self {
        Self {
            by_id: HashMap::new(),
            side_effects: 0,
        }
    }

    /// 规范化指纹键。PROTOCOL §12 要求对规范化后的
    /// `(request_id, method, session_id, params)` 取 SHA-256；本实验为避免
    /// 引入额外加密依赖，使用规范化后的规范 JSON 字符串作为等价稳定键。
    /// 相等/冲突判定语义与 SHA-256 指纹一致；正式 host 必须换成 SHA-256。
    fn fingerprint(envelope: &Value) -> String {
        let req_id = envelope.get("request_id").and_then(|v| v.as_str()).unwrap_or("");
        let method = envelope.get("method").and_then(|v| v.as_str()).unwrap_or("");
        let session = envelope.get("session_id").and_then(|v| v.as_str()).unwrap_or("");
        let params = envelope.get("params").cloned().unwrap_or(json!({}));
        // 规范键：字段固定顺序 + params 按对象键排序（serde_json Map 默认 BTreeMap）。
        format!("{req_id}|{method}|{session}|{params}")
    }

    fn error(code: &str, message: &str, request_id: &str, details: Value) -> Value {
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": request_id,
            "ok": false,
            "error": {
                "code": code,
                "message": message,
                "retryable": false,
                "details": details,
            },
        })
    }

    /// 提交一条请求。返回响应信封（含 `replayed` 标记与副作用计数）。
    pub fn submit(&mut self, envelope: &Value) -> Value {
        let req_id = envelope
            .get("request_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let method = envelope.get("method").and_then(|v| v.as_str()).unwrap_or("");

        // §13 版本协商：版本不符直接返回 protocol_version_mismatch。
        let version = envelope.get("protocol_version").and_then(|v| v.as_u64()).unwrap_or(0);
        if version != PROTOCOL_VERSION as u64 {
            return Self::error(
                "protocol_version_mismatch",
                "unsupported protocol version",
                &req_id,
                json!({ "supported_versions": [PROTOCOL_VERSION] }),
            );
        }

        let fp = Self::fingerprint(envelope);

        if let Some(existing) = self.by_id.get(&req_id) {
            if existing.fingerprint == fp {
                // §12.2 同 ID 同内容：回放已留存结果，不重复执行副作用。
                let mut result = existing.result.clone();
                result["replayed"] = json!(true);
                return json!({
                    "protocol_version": PROTOCOL_VERSION,
                    "request_id": req_id,
                    "ok": true,
                    "result": result,
                    "side_effects": self.side_effects,
                });
            }
            // §12.3 同 ID 不同内容：拒绝，request_conflict。
            return Self::error(
                "request_conflict",
                "same request_id carries a different method/session/params",
                &req_id,
                json!({ "request_id": req_id }),
            );
        }

        // 首次请求：在适配层内做一次最小模拟执行。
        self.side_effects += 1;
        let result = self.simulate(method, envelope, &req_id);
        self.by_id.insert(
            req_id.clone(),
            Record {
                fingerprint: fp,
                result: result.clone(),
                completed: true,
            },
        );

        json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": req_id,
            "ok": true,
            "result": result,
            "side_effects": self.side_effects,
        })
    }

    /// 按任务号 / 原请求 ID 查留存结果（§5.7）。断线后先用原 ID 查询，不盲目重发。
    pub fn lookup(&self, request_id: Option<&str>, task_id: Option<&str>) -> Value {
        let record = request_id
            .and_then(|id| self.by_id.get(id))
            .or_else(|| {
                self.by_id
                    .values()
                    .find(|r| r.result.get("task_id").and_then(|t| t.as_str()) == task_id)
            });
        match record {
            Some(rec) => json!({
                "protocol_version": PROTOCOL_VERSION,
                "ok": true,
                "result": {
                    "task_id": rec.result.get("task_id").cloned().unwrap_or(json!(null)),
                    "status": if rec.completed { "done" } else { "queued" },
                    "result": rec.result.get("result").cloned().unwrap_or(json!(null)),
                },
            }),
            None => Self::error(
                "task_not_found",
                "no stored result for the given task/request id",
                request_id.unwrap_or(""),
                json!({ "task_id": task_id }),
            ),
        }
    }

    /// 最小模拟：按方法产出占位结果。不接触真实工程、进程或渲染。
    fn simulate(&mut self, method: &str, envelope: &Value, _req_id: &str) -> Value {
        match method {
            "status" => json!({
                "session_id": envelope.get("session_id").cloned().unwrap_or(json!("demo")),
                "generation": 1,
                "snapshot": { "phase": "running", "stale": false },
                "collected_at": "2026-12-21T08:00:00Z",
            }),
            "open" => json!({
                "task_id": "task-1",
                "session_id": envelope.get("session_id").cloned().unwrap_or(json!("demo")),
                "generation": 1,
                "status": "queued",
            }),
            "motion" => json!({
                "task_id": "task-2",
                "status": "queued",
                "sequence": envelope.get("params").and_then(|p| p.get("sequence")).cloned().unwrap_or(json!([])),
            }),
            "capture" => json!({ "task_id": "task-3", "status": "queued" }),
            "hello" => json!({
                "protocol_version": PROTOCOL_VERSION,
                "server_version": "0.1.0",
                "capabilities": ["idempotent-replay"],
                "session_count": 1,
            }),
            other => json!({ "task_id": json!(null), "status": "queued", "method": other }),
        }
    }

    pub fn side_effects(&self) -> u32 {
        self.side_effects
    }
}
