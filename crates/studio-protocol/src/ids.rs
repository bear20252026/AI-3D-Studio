//! 稳定标识类型：请求 ID、会话 ID、任务 ID、会话代次。
//!
//! 所有 ID 都是不透明字符串，只做格式校验，不解析其内部结构。
//! 推荐生成方式见 `PROTOCOL.md` 的「ID 语义」一节。

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// 校验请求 ID：8–64 字符，首字符字母数字，其余字母数字 / `.` / `_` / `-`。
fn valid_request_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !(8..=64).contains(&bytes.len()) {
        return false;
    }
    let first = bytes[0];
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    bytes[1..].iter().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// 校验会话 ID：1–64 字符，小写字母数字，分隔符 `-` / `_`。
fn valid_session_id(s: &str) -> bool {
    let bytes = s.as_bytes();
    if !(1..=64).contains(&bytes.len()) {
        return false;
    }
    let first = bytes[0];
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return false;
    }
    bytes[1..].iter().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

/// 校验任务 ID：固定前缀 `task-`，后接 1–16 位十进制数字。
fn valid_task_id(s: &str) -> bool {
    let Some(rest) = s.strip_prefix("task-") else {
        return false;
    };
    (1..=16).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_digit())
}

macro_rules! opaque_id {
    ($name:ident, $check:ident, $docs:expr) => {
        #[doc = $docs]
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            /// 取字符串切片。
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = String;
            fn try_from(value: String) -> Result<Self, Self::Error> {
                if $check(&value) {
                    Ok(Self(value))
                } else {
                    Err(format!("invalid {}: {value:?}", stringify!($name)))
                }
            }
        }

        impl TryFrom<&str> for $name {
            type Error = String;
            fn try_from(value: &str) -> Result<Self, Self::Error> {
                value.to_string().try_into()
            }
        }

        impl FromStr for $name {
            type Err = String;
            fn from_str(value: &str) -> Result<Self, Self::Err> {
                value.try_into()
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> String {
                id.0
            }
        }
    };
}

opaque_id!(
    RequestId,
    valid_request_id,
    "请求 ID。由调用方生成，逻辑请求范围内唯一；\
     幂等重试时必须复用同一请求 ID。推荐格式 `req-<ulid>`。"
);

opaque_id!(
    SessionId,
    valid_session_id,
    "会话 ID。由调用方在 `open` 时指定的会话名称，后续请求凭它访问同一常驻会话。"
);

opaque_id!(
    TaskId,
    valid_task_id,
    "任务 ID。由服务端分配，格式 `task-<序号>`，用于按任务查询结果与订阅任务事件。"
);

/// 会话代次（generation）。
///
/// 从 1 开始计数：同一工程每重新载入一次（页面崩溃后重开、显式停止后再次打开、
/// WebGL 上下文丢失后重建）代次加一。旧代次产生的结果不得混入新代次。
/// 未绑定工程时为 0。
pub type Generation = u32;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_id_rules() {
        assert!(RequestId::try_from("req-01J7XK2ABCD").is_ok());
        assert!(RequestId::try_from("aBc123_-xy").is_ok());
        assert!(RequestId::try_from("").is_err());
        assert!(RequestId::try_from("ab").is_err());
        assert!(RequestId::try_from("req/space").is_err());
    }

    #[test]
    fn session_id_rules() {
        assert!(SessionId::try_from("demo").is_ok());
        assert!(SessionId::try_from("scene-01").is_ok());
        assert!(SessionId::try_from("Demo").is_err());
        assert!(SessionId::try_from("").is_err());
    }

    #[test]
    fn task_id_rules() {
        assert!(TaskId::try_from("task-17").is_ok());
        assert!(TaskId::try_from("task-0000000000000001").is_ok());
        assert!(TaskId::try_from("task-abc").is_err());
        assert!(TaskId::try_from("task-").is_err());
    }
}
