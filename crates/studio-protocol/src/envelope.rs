//! 请求 / 响应信封。
//!
//! 命令通道为 UTF-8 NDJSON：一行一条 JSON。请求信封固定字段
//! `protocol_version`、`request_id`、`session_id`、`method`、`params`；
//! 响应信封固定 `protocol_version`、`request_id`、`ok`、`result | error`。

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::enums::Method;
use crate::error::ErrorBody;
use crate::ids::RequestId;
use crate::version::PROTOCOL_VERSION;

/// 请求信封。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestEnvelope {
    pub protocol_version: u32,
    pub request_id: RequestId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<crate::ids::SessionId>,
    pub method: Method,
    #[serde(default)]
    pub params: Value,
}

impl RequestEnvelope {
    /// 构造一个请求信封（参数先以 `serde_json::Value` 携带）。
    pub fn new(
        request_id: RequestId,
        session_id: Option<crate::ids::SessionId>,
        method: Method,
        params: Value,
    ) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            request_id,
            session_id,
            method,
            params,
        }
    }

    /// 按具体参数类型解析 `params`；形状不符时返回 `invalid_argument`。
    pub fn parse_params<T: DeserializeOwned>(&self) -> Result<T, ErrorBody> {
        serde_json::from_value(self.params.clone()).map_err(|err| {
            ErrorBody::new(
                crate::enums::ErrorCode::InvalidArgument,
                format!("params 无法解析为 {}: {err}", std::any::type_name::<T>()),
            )
        })
    }
}

/// 响应信封。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResponseEnvelope {
    pub protocol_version: u32,
    pub request_id: RequestId,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

impl ResponseEnvelope {
    /// 成功响应：把结果序列化为 JSON 放入 `result`。
    pub fn success<T: Serialize>(
        request_id: RequestId,
        result: &T,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            protocol_version: PROTOCOL_VERSION,
            request_id,
            ok: true,
            result: Some(serde_json::to_value(result)?),
            error: None,
        })
    }

    /// 失败响应。
    pub fn failure(request_id: RequestId, error: ErrorBody) -> Self {
        Self {
            protocol_version: PROTOCOL_VERSION,
            request_id,
            ok: false,
            result: None,
            error: Some(error),
        }
    }

    /// 按具体结果类型解析 `result`。
    pub fn parse_result<T: DeserializeOwned>(&self) -> Result<T, ErrorBody> {
        match &self.result {
            Some(value) => serde_json::from_value(value.clone()).map_err(|err| {
                ErrorBody::new(
                    crate::enums::ErrorCode::Internal,
                    format!("result 无法解析为 {}: {err}", std::any::type_name::<T>()),
                )
            }),
            None => Err(ErrorBody::new(
                crate::enums::ErrorCode::Internal,
                "响应缺少 result 字段",
            )),
        }
    }
}
