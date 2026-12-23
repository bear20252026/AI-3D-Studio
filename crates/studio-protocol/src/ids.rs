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
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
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
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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

impl RequestId {
    /// 服务端解析失败 / 畸形帧兜底用的固定合法请求 ID；不参与真实请求配对。
    pub fn parse_error() -> Self {
        Self("req-parse-error".to_string())
    }
}

/// 会话代次（generation）。
///
/// 从 1 开始计数：同一工程每重新载入一次（页面崩溃后重开、显式停止后再次打开、
/// WebGL 上下文丢失后重建）代次加一。旧代次产生的结果不得混入新代次。
/// 未绑定工程时为 0。
pub type Generation = u32;

fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn valid_project_version(s: &str) -> bool {
    match s.strip_prefix("pv1:") {
        Some(rest) => is_lower_hex64(rest),
        None => false,
    }
}

fn valid_object_namespace(ns: &str) -> bool {
    let b = ns.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn valid_object_id(id: &str) -> bool {
    let b = id.as_bytes();
    (1..=64).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'_' | b'-')
        })
}

fn valid_target_object_id(s: &str) -> bool {
    let mut parts = s.split(':');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("obj"), Some(ns), Some(id), None) => {
            valid_object_namespace(ns) && valid_object_id(id)
        }
        _ => false,
    }
}

/// 工程版本标识。
///
/// 形式 `pv1:<sha256 小写十六进制>`，由后台按工程**字节内容摘要**生成：
/// 同一内容取值稳定，内容变化必然变化。M1 只读写原版 `.humanoit`，
/// 摘要取工程包字节（与 `ProjectDigest.sha256` 同源）。抓图结果通过
/// `project_version` + 文件摘要定位到确定的工程版本。
///
/// 协议层不出现 `.op` 文档、Jian 或编辑器 UI / 线程类型；本标识仅是
/// Studio 自身的不透明版本句柄。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ProjectVersion(String);

impl ProjectVersion {
    /// 由工程内容 SHA-256 十六进制构造版本标识。
    pub fn from_content_sha256(hex: &str) -> Result<Self, String> {
        if !is_lower_hex64(hex) {
            return Err(format!("非法工程内容摘要: {hex:?}"));
        }
        Ok(Self(format!("pv1:{hex}")))
    }

    /// 取版本串中的内容摘要十六进制部分（去掉 `pv1:` 前缀）。
    pub fn digest_hex(&self) -> &str {
        self.0.strip_prefix("pv1:").unwrap_or(&self.0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ProjectVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for ProjectVersion {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ProjectVersion {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if valid_project_version(&value) {
            Ok(Self(value))
        } else {
            Err(format!("非法工程版本标识: {value:?}"))
        }
    }
}

impl TryFrom<&str> for ProjectVersion {
    type Error = String;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.to_string().try_into()
    }
}

impl FromStr for ProjectVersion {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.try_into()
    }
}

impl From<ProjectVersion> for String {
    fn from(v: ProjectVersion) -> String {
        v.0
    }
}

/// Studio 内部目标对象 ID。
///
/// 形式 `obj:<namespace>:<id>`，例如 `obj:bone:hair-tail-01`、
/// `obj:cloth:skirt-layer-03`。仅作为 Studio 自身对象标识，不引入
/// `.op` 文档、Jian 或编辑器 UI 类型。M1 只预留字段，不实现对象级
/// 过滤 / 写入语义；多 AI 同时编辑、对象级冲突检查在 M3 启用。
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct TargetObjectId(String);

impl TargetObjectId {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// 命名空间段（`obj:` 之后、第二段之前）。
    pub fn namespace(&self) -> &str {
        self.0.split(':').nth(1).unwrap_or("")
    }
}

impl fmt::Display for TargetObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for TargetObjectId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for TargetObjectId {
    type Error = String;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if valid_target_object_id(&value) {
            Ok(Self(value))
        } else {
            Err(format!("非法目标对象 ID: {value:?}"))
        }
    }
}

impl TryFrom<&str> for TargetObjectId {
    type Error = String;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.to_string().try_into()
    }
}

impl FromStr for TargetObjectId {
    type Err = String;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.try_into()
    }
}

impl From<TargetObjectId> for String {
    fn from(v: TargetObjectId) -> String {
        v.0
    }
}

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

    #[test]
    fn project_version_rules() {
        let v = ProjectVersion::from_content_sha256(
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
        )
        .unwrap();
        assert_eq!(
            v.as_str(),
            "pv1:9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
        assert_eq!(
            v.digest_hex(),
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        );
        assert!(ProjectVersion::try_from(
            "pv1:9F86D081884C7D659A2FEAA0C55AD015A3BF4F1B2B0B822CD15D6C15B0F00A08"
        )
        .is_err());
        assert!(ProjectVersion::try_from("sha256:9f86d081").is_err());
        assert!(ProjectVersion::from_content_sha256("short").is_err());
    }

    #[test]
    fn target_object_id_rules() {
        assert!(TargetObjectId::try_from("obj:bone:hair-tail-01").is_ok());
        assert!(TargetObjectId::try_from("obj:cloth:skirt.layer_03").is_ok());
        let id = TargetObjectId::try_from("obj:bone:hair-tail-01").unwrap();
        assert_eq!(id.namespace(), "bone");
        assert!(TargetObjectId::try_from("obj:Bone:hair").is_err());
        assert!(TargetObjectId::try_from("obj:bone hair:x").is_err());
        assert!(TargetObjectId::try_from("bone:hair-tail-01").is_err());
        assert!(TargetObjectId::try_from("obj:.:x").is_err());
    }
}
