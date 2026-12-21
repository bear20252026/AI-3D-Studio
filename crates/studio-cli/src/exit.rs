//! 稳定退出码表与 stdout / stderr 输出约定。
//!
//! **stdout 只输出机器可读 JSON**（成功为结果信封，失败为结构化错误信封）；
//! 诊断、进度、人类可读提示写 stderr。退出码稳定如下（与 `tests/cli/README.md`
//! 保持一致，07 集成与后续 MCP 可依赖）：
//!
//! | 退出码 | 含义 | 对应协议错误码 / 场景 |
//! | --- | --- | --- |
//! | 0 | 成功 | — |
//! | 2 | 参数 / 用法错误 | `invalid_argument`；CLI 本地参数校验失败 |
//! | 3 | 后台不可达 | `daemon_unavailable`（未启动 / 管道断开 / 端点连不上） |
//! | 4 | 协议版本不匹配 | `protocol_version_mismatch` |
//! | 5 | 缺少用户确认 | `consent_required` |
//! | 6 | 缺少本机资源 | `missing_assets` |
//! | 7 | 会话不存在 | `session_not_found` |
//! | 8 | 繁忙 / 队列满 | `busy`、`queue_full` |
//! | 9 | 请求冲突 | `request_conflict`（同 ID 不同内容） |
//! | 10 | 等待超时 / 任务未完成 | `timeout` |
//! | 11 | 其他服务错误 | `session_conflict`、`project_changed`、`task_not_found`、`worker_failed`、`webgl_context_lost`、`internal`、响应格式错误 |
//! | 13 | 写操作响应丢失，结果未知 | 写命令已发送但未收到响应；按原 `request_id` 查询仍无留存结果 |

use std::io::Write as _;

use serde_json::{json, Value};

use studio_protocol::enums::ErrorCode;
use studio_protocol::ids::RequestId;
use studio_protocol::version::PROTOCOL_VERSION;

pub const EXIT_OK: i32 = 0;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_DAEMON_UNAVAILABLE: i32 = 3;
pub const EXIT_PROTOCOL_MISMATCH: i32 = 4;
pub const EXIT_CONSENT_REQUIRED: i32 = 5;
pub const EXIT_MISSING_ASSETS: i32 = 6;
pub const EXIT_SESSION_NOT_FOUND: i32 = 7;
pub const EXIT_BUSY: i32 = 8;
pub const EXIT_REQUEST_CONFLICT: i32 = 9;
pub const EXIT_TIMEOUT: i32 = 10;
pub const EXIT_SERVICE_ERROR: i32 = 11;
pub const EXIT_RESULT_UNKNOWN: i32 = 13;

/// 协议错误码 → 稳定退出码。
pub fn exit_for_protocol(code: &ErrorCode) -> i32 {
    match code {
        ErrorCode::InvalidArgument => EXIT_USAGE,
        ErrorCode::ProtocolVersionMismatch => EXIT_PROTOCOL_MISMATCH,
        ErrorCode::ConsentRequired => EXIT_CONSENT_REQUIRED,
        ErrorCode::MissingAssets => EXIT_MISSING_ASSETS,
        ErrorCode::SessionNotFound => EXIT_SESSION_NOT_FOUND,
        ErrorCode::Busy | ErrorCode::QueueFull => EXIT_BUSY,
        ErrorCode::RequestConflict => EXIT_REQUEST_CONFLICT,
        ErrorCode::Timeout => EXIT_TIMEOUT,
        ErrorCode::DaemonUnavailable => EXIT_DAEMON_UNAVAILABLE,
        ErrorCode::SessionConflict
        | ErrorCode::ProjectChanged
        | ErrorCode::TaskNotFound
        | ErrorCode::WorkerFailed
        | ErrorCode::WebglContextLost
        | ErrorCode::Internal => EXIT_SERVICE_ERROR,
    }
}

/// 成功响应信封（stdout）。
pub fn success_envelope(request_id: &RequestId, result: Value) -> Value {
    json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": request_id.as_str(),
        "ok": true,
        "result": result,
    })
}

/// 错误响应信封（stdout）。`code` 使用协议错误码字面量；CLI 本地场景
/// 可使用 `invalid_argument` / `daemon_unavailable` / `protocol_version_mismatch` /
/// `timeout` / `internal` / `malformed_response` / `result_unknown`。
pub fn error_envelope(
    request_id: Option<&RequestId>,
    code: &str,
    message: impl Into<String>,
    retryable: bool,
    details: Option<Value>,
) -> Value {
    let mut error = json!({
        "code": code,
        "message": message.into(),
        "retryable": retryable,
    });
    if let Some(details) = details {
        error["details"] = details;
    }
    json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": request_id.map(|id| id.as_str()).unwrap_or_default(),
        "ok": false,
        "error": error,
    })
}

/// 写一行紧凑 JSON 到 stdout；任何写入失败按本地错误处理（不 panic）。
pub fn write_stdout_json(value: &Value) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", value)?;
    out.flush()
}

/// 人类可读提示写 stderr（不进入协议流）。
pub fn stderr_hint(message: &str) {
    let _ = writeln!(std::io::stderr(), "{message}");
}

/// 本地错误码字面量常量（避免散落字符串）。
#[allow(dead_code)]
pub mod local_code {
    pub const INVALID_ARGUMENT: &str = "invalid_argument";
    pub const DAEMON_UNAVAILABLE: &str = "daemon_unavailable";
    pub const PROTOCOL_VERSION_MISMATCH: &str = "protocol_version_mismatch";
    pub const TIMEOUT: &str = "timeout";
    pub const INTERNAL: &str = "internal";
    pub const MALFORMED_RESPONSE: &str = "malformed_response";
    pub const RESULT_UNKNOWN: &str = "result_unknown";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_are_stable() {
        assert_eq!(exit_for_protocol(&ErrorCode::ConsentRequired), 5);
        assert_eq!(exit_for_protocol(&ErrorCode::MissingAssets), 6);
        assert_eq!(exit_for_protocol(&ErrorCode::SessionNotFound), 7);
        assert_eq!(exit_for_protocol(&ErrorCode::Busy), 8);
        assert_eq!(exit_for_protocol(&ErrorCode::QueueFull), 8);
        assert_eq!(exit_for_protocol(&ErrorCode::RequestConflict), 9);
        assert_eq!(exit_for_protocol(&ErrorCode::Timeout), 10);
        assert_eq!(exit_for_protocol(&ErrorCode::WorkerFailed), 11);
        assert_eq!(exit_for_protocol(&ErrorCode::DaemonUnavailable), 3);
        assert_eq!(exit_for_protocol(&ErrorCode::InvalidArgument), 2);
    }

    #[test]
    fn envelopes_are_json_objects() {
        let id = RequestId::try_from("req-01J7TEST0001").unwrap();
        let ok = success_envelope(&id, json!({"task_id": "task-1"}));
        assert!(ok["ok"].as_bool().unwrap());
        let err = error_envelope(Some(&id), local_code::TIMEOUT, "t", true, None);
        assert!(!err["ok"].as_bool().unwrap());
        assert_eq!(err["error"]["code"], "timeout");
    }
}
