//! 请求指纹与幂等 / 冲突判定。
//!
//! 规则（与 `PROTOCOL.md`「幂等与重试」一致）：
//!
//! - 同一 `request_id` 携带**相同**方法、会话与参数 → 视为同一请求，
//!   服务端回放已留存结果，不重复执行副作用。
//! - 同一 `request_id` 携带**不同**方法 / 会话 / 参数 → 拒绝，
//!   返回 `request_conflict`。
//! - 响应丢失需要重发时，必须沿用原请求 ID；跳跃、换装等有副作用的
//!   操作禁止盲目重发，先按原请求 ID / 任务号查结果。

use serde_json::json;
use sha2::{Digest, Sha256};

use crate::envelope::RequestEnvelope;

/// 计算请求指纹：对规范化后的（request_id, method, session_id, params）
/// 取 SHA-256 十六进制。指纹只用于同 ID 内容比对，不作为加密签名。
pub fn fingerprint(req: &RequestEnvelope) -> String {
    let canonical = json!({
        "request_id": req.request_id.as_str(),
        "method": serde_json::to_value(&req.method).unwrap_or_default(),
        "session_id": req.session_id.as_ref().map(|s| s.as_str()),
        "params": &req.params,
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&canonical).unwrap_or_default());
    format!("{:x}", hasher.finalize())
}

/// 两次请求的关系判定。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplayDecision {
    /// 请求 ID 不同：新请求，正常受理。
    New,
    /// 请求 ID 相同且指纹一致：回放已存结果。
    Replay,
    /// 请求 ID 相同但指纹不一致：冲突，返回 `request_conflict`。
    Conflict,
}

/// 比对已留存请求与新到请求。
pub fn classify(existing: &RequestEnvelope, incoming: &RequestEnvelope) -> ReplayDecision {
    if existing.request_id != incoming.request_id {
        return ReplayDecision::New;
    }
    if fingerprint(existing) == fingerprint(incoming) {
        ReplayDecision::Replay
    } else {
        ReplayDecision::Conflict
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enums::Method;
    use crate::ids::{RequestId, SessionId};
    use serde_json::json;

    fn make(id: &str, method: Method, params: serde_json::Value) -> RequestEnvelope {
        RequestEnvelope::new(
            RequestId::try_from(id).unwrap(),
            Some(SessionId::try_from("demo").unwrap()),
            method,
            params,
        )
    }

    #[test]
    fn same_id_same_content_is_replay() {
        let a = make(
            "req-01J7FP0001",
            Method::Open,
            json!({ "project_path": "a.humanoit" }),
        );
        let b = make(
            "req-01J7FP0001",
            Method::Open,
            json!({ "project_path": "a.humanoit" }),
        );
        assert_eq!(classify(&a, &b), ReplayDecision::Replay);
        assert_eq!(fingerprint(&a), fingerprint(&b));
    }

    #[test]
    fn same_id_different_params_is_conflict() {
        let a = make(
            "req-01J7FP0002",
            Method::Open,
            json!({ "project_path": "a.humanoit" }),
        );
        let b = make(
            "req-01J7FP0002",
            Method::Open,
            json!({ "project_path": "b.humanoit" }),
        );
        assert_eq!(classify(&a, &b), ReplayDecision::Conflict);
    }

    #[test]
    fn same_id_different_method_is_conflict() {
        let a = make("req-01J7FP0003", Method::Open, json!({}));
        let b = make("req-01J7FP0003", Method::Status, json!({}));
        assert_eq!(classify(&a, &b), ReplayDecision::Conflict);
    }

    #[test]
    fn different_id_is_new() {
        let a = make("req-01J7FP0004", Method::Open, json!({}));
        let b = make("req-01J7FP0005", Method::Open, json!({}));
        assert_eq!(classify(&a, &b), ReplayDecision::New);
    }
}
