//! 请求 ID 生成与解析。
//!
//! 协议 `request_id`：8–64 字符，首字符字母数字，其余字母数字 / `.` / `_` / `-`。
//! CLI 默认生成 `req-<16 位随机字母数字>`；调用方可用 `--request-id` 指定，
//! 只读请求的安全重试必须复用同一请求 ID（协议 §12 幂等规则）。

use std::time::{SystemTime, UNIX_EPOCH};

use studio_protocol::ids::RequestId;

/// 生成一个新的请求 ID（`req-` 前缀 + 16 位小写字母数字）。
pub fn generate() -> RequestId {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id() as u128;
    let mut state =
        nanos.wrapping_mul(6364136223846793005) ^ (pid as u128).wrapping_mul(1442695040888963407);
    let mut chars = String::with_capacity(16);
    const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    for _ in 0..16 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let idx = (state >> 33) % ALPHABET.len() as u128;
        chars.push(ALPHABET[idx as usize] as char);
    }
    RequestId::try_from(format!("req-{chars}"))
        .expect("generated request id must match protocol format")
}

/// 解析调用方指定的请求 ID；格式非法时返回协议错误描述。
pub fn parse(spec: &str) -> Result<RequestId, String> {
    RequestId::try_from(spec.to_string()).map_err(|e| e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_ids_match_format() {
        for _ in 0..64 {
            let id = generate();
            assert!(id.as_str().len() >= 8 && id.as_str().len() <= 64);
            assert!(id.as_str().starts_with("req-"));
            assert!(RequestId::try_from(id.as_str().to_string()).is_ok());
        }
    }

    #[test]
    fn rejects_bad_spec() {
        assert!(parse("ab").is_err());
        assert!(parse("req/space").is_err());
        assert!(parse("req-01J7OK").is_ok());
    }
}
