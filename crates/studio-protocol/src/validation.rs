//! 信封校验：版本、ID、会话归属与各方法参数形状。
//!
//! 这里只做协议层静态校验（类型 / 存在性 / 取值范围）；业务可行性
//! （资源是否齐全、会话是否繁忙等）由 host 在实现侧判定。

use serde_json::Value;

use crate::enums::{ErrorCode, Method};
use crate::envelope::RequestEnvelope;
use crate::error::{ErrorBody, ErrorDetails};
use crate::version::{PROTOCOL_VERSION, WORKER_MAX_LINE_BYTES};

fn invalid(message: impl Into<String>) -> ErrorBody {
    ErrorBody::new(ErrorCode::InvalidArgument, message)
}

fn as_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// 校验请求信封；不通过时返回结构化错误体。
pub fn validate_request(req: &RequestEnvelope) -> Result<(), ErrorBody> {
    if req.protocol_version != PROTOCOL_VERSION {
        return Err(ErrorBody::new(
            ErrorCode::ProtocolVersionMismatch,
            format!(
                "protocol_version {} 不受支持，服务端版本 {}",
                req.protocol_version, PROTOCOL_VERSION
            ),
        )
        .with_details(ErrorDetails {
            supported_versions: Some(vec![PROTOCOL_VERSION]),
            ..Default::default()
        }));
    }

    if req.method.requires_session() && req.session_id.is_none() {
        return Err(invalid(format!(
            "method `{}` 必须携带 session_id",
            serde_json::to_string(&req.method).unwrap_or_default()
        )));
    }

    let v = &req.params;
    match req.method {
        Method::Hello => {
            if v.get("client_protocol_version").is_none() {
                return Err(invalid("hello.params 缺少 client_protocol_version"));
            }
        }
        Method::Open => match as_str(v, "project_path") {
            Some(p) if !p.is_empty() => {}
            _ => return Err(invalid("open.params.project_path 必须是非空字符串")),
        },
        Method::Status => {}
        Method::Motion => {
            let Some(seq) = v.get("sequence").and_then(Value::as_array) else {
                return Err(invalid("motion.params.sequence 必须是非空数组"));
            };
            if seq.is_empty() {
                return Err(invalid("motion.params.sequence 不能为空"));
            }
            for step in seq {
                if as_str(step, "action").is_none() {
                    return Err(invalid("motion.step.action 必须是字符串"));
                }
                match step.get("duration_ms").and_then(Value::as_u64) {
                    Some(d) if d > 0 => {}
                    _ => return Err(invalid("motion.step.duration_ms 必须为正整数")),
                }
            }
        }
        Method::Capture => {
            if let Some(w) = v.get("width").and_then(Value::as_u64) {
                if w == 0 {
                    return Err(invalid("capture.params.width 不能为 0"));
                }
            }
            if let Some(h) = v.get("height").and_then(Value::as_u64) {
                if h == 0 {
                    return Err(invalid("capture.params.height 不能为 0"));
                }
            }
        }
        Method::Stop => {}
        Method::Result => {
            let task = as_str(v, "task_id");
            let req = as_str(v, "request_id");
            let has_task = task.is_some_and(|t| !t.is_empty());
            let has_req = req.is_some_and(|t| !t.is_empty());
            if !has_task && !has_req {
                return Err(invalid("result.params 必须提供 task_id 或 request_id 之一"));
            }
        }
        Method::Metrics => {}
        Method::Subscribe => {
            let Some(topics) = v.get("topics").and_then(Value::as_array) else {
                return Err(invalid("subscribe.params.topics 必须是非空数组"));
            };
            if topics.is_empty() || topics.iter().any(|t| !t.is_string()) {
                return Err(invalid("subscribe.params.topics 必须为非空字符串数组"));
            }
        }
    }

    Ok(())
}

/// 单行帧大小上限（命令通道与工作进程协议一致）。
pub const fn max_line_bytes() -> u32 {
    WORKER_MAX_LINE_BYTES
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::{RequestId, SessionId};
    use serde_json::json;

    fn envelope(method: Method, params: Value, session: bool) -> RequestEnvelope {
        RequestEnvelope {
            protocol_version: PROTOCOL_VERSION,
            request_id: RequestId::try_from("req-01J7TEST0001").unwrap(),
            session_id: session.then(|| SessionId::try_from("demo").unwrap()),
            method,
            params,
        }
    }

    #[test]
    fn version_mismatch_rejected() {
        let mut req = envelope(Method::Status, json!({}), true);
        req.protocol_version = 99;
        let err = validate_request(&req).unwrap_err();
        assert_eq!(err.code, ErrorCode::ProtocolVersionMismatch);
    }

    #[test]
    fn missing_session_rejected() {
        let req = envelope(Method::Status, json!({}), false);
        assert!(validate_request(&req).is_err());
    }

    #[test]
    fn motion_requires_nonempty_sequence() {
        let req = envelope(Method::Motion, json!({ "sequence": [] }), true);
        assert!(validate_request(&req).is_err());
        let ok = envelope(
            Method::Motion,
            json!({ "sequence": [{ "action": "walk", "duration_ms": 800 }] }),
            true,
        );
        assert!(validate_request(&ok).is_ok());
    }
}
