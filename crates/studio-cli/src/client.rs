//! 命令客户端：连接、请求 / 响应匹配、超时与安全重试。
//!
//! ## 重试与写操作安全约定（Issue #6 / 协议 §12）
//!
//! * 只读方法（`hello` / `status` / `result`）：传输层连接失败、超时或连接中断
//!   时，使用**同一请求 ID** 有限次重试（默认最多 2 次），不更换请求 ID。
//! * 写方法（`open` / `motion` / `capture` / `stop`）：**绝不盲目重发**。
//!   请求已发送但未收到响应（读超时 / 连接中断 / 对端关闭）后，客户端用同一原
//!   `request_id` 调用 `result` 查询留存结果：
//!   * 查询到记录 → 输出留存结果（退出码 0）；
//!   * 查不到（`task_not_found`）或查询本身不可达 → 输出“结果未知”结构化 JSON，
//!     退出码 13，提示调用方稍后用原 `request_id` 查 `result`；
//!   * 不重发原写命令，不创建第二条相同副作用请求。
//! * CLI 进程退出只关闭自身连接，不向后台发送 `stop`；会话与后台继续运行。

use std::time::Duration;

use serde_json::{json, Value};

use studio_protocol::enums::{ErrorCode, Method};
use studio_protocol::envelope::RequestEnvelope;
use studio_protocol::error::ErrorBody;
use studio_protocol::ids::{RequestId, SessionId};
use studio_protocol::version::PROTOCOL_VERSION;

use crate::endpoint::Endpoint;
use crate::exit::{
    self, error_envelope, exit_for_protocol, success_envelope, local_code,
};
use crate::request_id;
use crate::transport::{Connection, ReadError};

/// 一次待发请求。
pub struct PreparedRequest {
    pub method: Method,
    pub session: Option<SessionId>,
    pub params: Value,
    pub request_id: RequestId,
    /// 是否为有副作用的写操作（决定丢失响应后的恢复策略）。
    pub side_effect: bool,
}

/// 调度结果：退出码 + 待写 stdout 的 JSON 信封 + 可选 stderr 提示。
pub struct CliOutcome {
    pub exit_code: i32,
    pub envelope: Value,
    pub hint: Option<String>,
}

/// 只读请求在传输层失败后的最大额外重试次数。
const READ_RETRY_LIMIT: u32 = 2;
/// 重试间隔（传输层瞬时故障）。
const RETRY_BACKOFF: Duration = Duration::from_millis(150);
/// 连接阶段（请求字节尚未发出）的有限尝试次数；对写操作同样安全，
/// 因为此时没有任何副作用请求到达后台。
const CONNECT_ATTEMPTS: u32 = 3;
const CONNECT_BACKOFF: Duration = Duration::from_millis(120);

pub struct Client {
    endpoint: Endpoint,
    timeout: Duration,
}

impl Client {
    pub fn new(endpoint: Endpoint, timeout: Duration) -> Self {
        Self { endpoint, timeout }
    }

    /// 执行请求（含分类、重试与丢失恢复）。
    pub async fn call(&self, req: PreparedRequest) -> CliOutcome {
        let envelope = RequestEnvelope::new(
            req.request_id.clone(),
            req.session.clone(),
            req.method,
            req.params.clone(),
        );

        if req.side_effect {
            self.call_write(envelope, &req).await
        } else {
            self.call_read(envelope, &req).await
        }
    }

    // —— 只读请求：传输层有限次重试，同一请求 ID ——

    async fn call_read(
        &self,
        envelope: RequestEnvelope,
        req: &PreparedRequest,
    ) -> CliOutcome {
        let mut attempt = 0;
        loop {
            match self.roundtrip(envelope.clone()).await {
                Ok(resp) => return self.from_response(req, resp),
                Err(err) => {
                    if attempt >= READ_RETRY_LIMIT {
                        return self.transport_failure(&req.request_id, err);
                    }
                    attempt += 1;
                    crate::exit::stderr_hint(&format!(
                        "请求失败（第 {attempt} 次重试）：{err}"
                    ));
                    tokio::time::sleep(RETRY_BACKOFF).await;
                }
            }
        }
    }

    // —— 写请求：不重发；丢失响应后按原 request_id 查 result ——

    async fn call_write(
        &self,
        envelope: RequestEnvelope,
        req: &PreparedRequest,
    ) -> CliOutcome {
        match self.roundtrip(envelope).await {
            Ok(resp) => self.from_response(req, resp),
            // 连接阶段失败：请求字节尚未发出，按后台不可达处理，不进入丢失恢复。
            Err(RoundtripErrorShim::Connect(io)) => CliOutcome {
                exit_code: exit::EXIT_DAEMON_UNAVAILABLE,
                envelope: error_envelope(
                    Some(&req.request_id),
                    local_code::DAEMON_UNAVAILABLE,
                    format!("无法连接后台服务（{}）：{io}", self.endpoint.describe()),
                    true,
                    Some(json!({ "endpoint": self.endpoint.describe() })),
                ),
                hint: Some("后台不可达".into()),
            },
            // 已连接后写入 / 读取失败：不重发，按原 request_id 查 result。
            Err(err) => {
                crate::exit::stderr_hint(&format!(
                    "写操作未收到响应：{err}；按原 request_id 查询留存结果，不重发命令"
                ));
                self.recover_lost_write(req).await
            }
        }
    }

    /// 丢失响应后的恢复查询：`result{request_id: <原请求 ID>}`。
    async fn recover_lost_write(&self, req: &PreparedRequest) -> CliOutcome {
        let query_id = request_id::generate();
        let query_params = json!({ "request_id": req.request_id.as_str() });
        let query_envelope = RequestEnvelope::new(
            query_id.clone(),
            None,
            Method::Result,
            query_params,
        );

        match self.roundtrip(query_envelope).await {
            Ok(resp) => {
                if !resp.ok {
                    let body = resp.error.unwrap_or(ErrorBody::new(
                        ErrorCode::Internal,
                        "结果查询返回错误",
                    ));
                    // 任务记录不存在：仍属“结果未知”，退出码 13。
                    if body.code == ErrorCode::TaskNotFound {
                        return Self::unknown_outcome(
                            &req.request_id,
                            "未查询到该请求的留存结果；写操作是否生效未知",
                        );
                    }
                    let envelope = error_envelope(
                        Some(&req.request_id),
                        body.code.as_str(),
                        &body.message,
                        body.retryable,
                        body.details.as_ref().map(|d| serde_json::to_value(d).unwrap_or(Value::Null)),
                    );
                    CliOutcome {
                        exit_code: exit_for_protocol(&body.code),
                        envelope,
                        hint: Some("结果查询失败；请稍后用原 request_id 重试 result".into()),
                    }
                } else {
                    let record = resp.result.unwrap_or(Value::Null);
                    let envelope = success_envelope(&req.request_id, record);
                    CliOutcome {
                        exit_code: exit::EXIT_OK,
                        envelope,
                        hint: Some(
                            "原响应丢失，已按原 request_id 查询到留存结果".into(),
                        ),
                    }
                }
            }
            Err(err) => Self::unknown_outcome(
                &req.request_id,
                &format!("结果查询暂时不可达（{err}）；请稍后用原 request_id 调用 result",),
            ),
        }
    }

    /// 结果未知的失败信封（退出码 13）。
    fn unknown_outcome(request_id: &RequestId, message: &str) -> CliOutcome {
        let envelope = error_envelope(
            Some(request_id),
            local_code::RESULT_UNKNOWN,
            message,
            false,
            Some(json!({
                "request_id": request_id.as_str(),
                "advice": "请稍后用 `studio result --request-id <原请求 ID>` 查询；不要重发写命令",
            })),
        );
        CliOutcome {
            exit_code: exit::EXIT_RESULT_UNKNOWN,
            envelope,
            hint: Some("写操作结果未知（退出码 13）；未重发命令".into()),
        }
    }

    /// 传输层失败（连不上 / 超时 / 中断）分类为本地错误信封。
    fn transport_failure(
        &self,
        request_id: &RequestId,
        err: RoundtripErrorShim,
    ) -> CliOutcome {
        let (code, message, retryable, exit_code, details): (&str, String, bool, i32, Option<Value>) =
            match &err {
                RoundtripErrorShim::Connect(io) => (
                    local_code::DAEMON_UNAVAILABLE,
                    format!("无法连接后台服务（{}）：{}", self.endpoint.describe(), io),
                    true,
                    exit::EXIT_DAEMON_UNAVAILABLE,
                    Some(json!({ "endpoint": self.endpoint.describe() })),
                ),
                RoundtripErrorShim::Read(ReadError::Timeout) => (
                    local_code::TIMEOUT,
                    "等待响应超时".to_string(),
                    true,
                    exit::EXIT_TIMEOUT,
                    None,
                ),
                RoundtripErrorShim::Read(ReadError::Closed) => (
                    local_code::DAEMON_UNAVAILABLE,
                    "后台服务在响应前关闭了连接".to_string(),
                    true,
                    exit::EXIT_DAEMON_UNAVAILABLE,
                    None,
                ),
                RoundtripErrorShim::Read(ReadError::Io(io)) => (
                    local_code::DAEMON_UNAVAILABLE,
                    format!("连接 IO 错误: {io}"),
                    true,
                    exit::EXIT_DAEMON_UNAVAILABLE,
                    None,
                ),
                RoundtripErrorShim::Read(ReadError::Malformed(m)) => (
                    local_code::MALFORMED_RESPONSE,
                    format!("响应格式错误: {m}"),
                    false,
                    exit::EXIT_SERVICE_ERROR,
                    None,
                ),
                RoundtripErrorShim::Write(io) => (
                    local_code::DAEMON_UNAVAILABLE,
                    format!("写入连接失败: {io}"),
                    true,
                    exit::EXIT_DAEMON_UNAVAILABLE,
                    None,
                ),
            };
        let envelope = error_envelope(
            Some(request_id),
            code,
            &message,
            retryable,
            details,
        );
        CliOutcome {
            exit_code,
            envelope,
            hint: Some(message.clone()),
        }
    }

    /// 单次连接 + 发送 + 读响应。
    async fn roundtrip(
        &self,
        envelope: RequestEnvelope,
    ) -> Result<studio_protocol::envelope::ResponseEnvelope, RoundtripErrorShim> {
        // 连接阶段重试：此时请求字节尚未发出，重试对只读 / 写操作都安全；
        // 一旦建立连接，后续写入 / 读取失败不再自动重发。
        let mut conn = {
            let mut attempt: u32 = 0;
            loop {
                match Connection::connect(&self.endpoint, self.timeout).await {
                    Ok(c) => break c,
                    Err(e) => {
                        if attempt + 1 >= CONNECT_ATTEMPTS {
                            return Err(RoundtripErrorShim::Connect(e));
                        }
                        attempt += 1;
                        tokio::time::sleep(CONNECT_BACKOFF).await;
                    }
                }
            }
        };

        let line = serde_json::to_string(&envelope)
            .map_err(|e| {
                RoundtripErrorShim::Write(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    format!("信封序列化失败: {e}"),
                ))
            })?;
        conn.write_line(&line)
            .await
            .map_err(RoundtripErrorShim::Write)?;

        let resp = conn
            .read_response(&envelope.request_id, self.timeout)
            .await
            .map_err(RoundtripErrorShim::Read)?;
        Ok(resp)
    }

    /// 收到响应后的版本校验、成功 / 错误分类。
    fn from_response(
        &self,
        req: &PreparedRequest,
        resp: studio_protocol::envelope::ResponseEnvelope,
    ) -> CliOutcome {
        if resp.protocol_version != PROTOCOL_VERSION {
            let envelope = error_envelope(
                Some(&req.request_id),
                local_code::PROTOCOL_VERSION_MISMATCH,
                format!(
                    "响应协议版本 {} 不受支持，本客户端协议版本 {PROTOCOL_VERSION}",
                    resp.protocol_version
                ),
                false,
                Some(json!({ "supported_versions": [PROTOCOL_VERSION] })),
            );
            return CliOutcome {
                exit_code: exit::EXIT_PROTOCOL_MISMATCH,
                envelope,
                hint: Some("协议版本不匹配".into()),
            };
        }

        if resp.ok {
            let result = resp.result.unwrap_or(Value::Null);
            let envelope = success_envelope(&req.request_id, result);
            return CliOutcome {
                exit_code: exit::EXIT_OK,
                envelope,
                hint: None,
            };
        }

        let body = resp.error.unwrap_or(ErrorBody::new(
            ErrorCode::Internal,
            "响应缺少错误体",
        ));
        let code_str = body.code.as_str().to_string();
        let envelope = error_envelope(
            Some(&req.request_id),
            &code_str,
            &body.message,
            body.retryable,
            body.details.as_ref().map(|d| serde_json::to_value(d).unwrap_or(Value::Null)),
        );
        CliOutcome {
            exit_code: exit_for_protocol(&body.code),
            envelope,
            hint: Some(body.message.clone()),
        }
    }
}

/// 单次往返失败分类（传输层内部使用）。
#[derive(Debug)]
pub enum RoundtripErrorShim {
    Connect(std::io::Error),
    Write(std::io::Error),
    Read(ReadError),
}

impl std::fmt::Display for RoundtripErrorShim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RoundtripErrorShim::Connect(e) => write!(f, "连接失败: {e}"),
            RoundtripErrorShim::Write(e) => write!(f, "写入失败: {e}"),
            RoundtripErrorShim::Read(e) => write!(f, "{e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 回归测试（Issue #13）：错误信封里的 `code` 必须是无引号的协议字面量。
    ///
    /// 旧实现用 `serde_json::to_string(&body.code)` 再 `trim_matches('"')`，
    /// 序列化失败时会回退成带双引号的 `"internal"`；这里固定走 `as_str()`。
    #[test]
    fn error_code_in_envelope_is_quoteless_literal() {
        for code in [
            ErrorCode::TaskNotFound,
            ErrorCode::WorkerFailed,
            ErrorCode::Internal,
            ErrorCode::Timeout,
            ErrorCode::InvalidArgument,
        ] {
            let body = ErrorBody::new(code, "simulated");
            let envelope = error_envelope(
                None,
                body.code.as_str(),
                &body.message,
                body.retryable,
                body.details.as_ref().map(|d| serde_json::to_value(d).unwrap_or(Value::Null)),
            );
            let rendered = envelope["error"]["code"].as_str().unwrap_or_default();
            assert_eq!(rendered, code.as_str());
            assert!(!rendered.contains('"'), "错误码不得被 JSON 双引号包裹: {rendered}");
        }
    }
}
