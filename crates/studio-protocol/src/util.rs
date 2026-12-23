//! 通用小校验工具。

/// 宽松校验 UTC RFC3339 时间戳：形如 `2026-12-21T13:00:00Z` 或带偏移。
///
/// 完整解析由实现侧（如 chrono）在需要时完成；协议层只保证格式形态，
/// 样例与服务端一律使用 UTC 与 `Z` 后缀。
pub fn is_rfc3339(value: &str) -> bool {
    let Some((date, time)) = value.split_once('T') else {
        return false;
    };
    let bytes = date.as_bytes();
    if date.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if time.is_empty() {
        return false;
    }
    // 末尾为 Z 或 ±HH:MM 偏移
    if time.ends_with('Z') {
        return true;
    }
    matches!(time.find('+'), Some(i) if i == time.len() - 6)
        || matches!(time.find('-'), Some(i) if i == time.len() - 6)
}

/// 校验小写十六进制 SHA-256（64 个十六进制字符）。
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_shape() {
        assert!(is_rfc3339("2026-12-21T13:00:00Z"));
        assert!(is_rfc3339("2026-12-21T13:00:00+08:00"));
        assert!(!is_rfc3339("2026-12-21 13:00:00"));
        assert!(!is_rfc3339(""));
    }

    #[test]
    fn sha256_shape() {
        assert!(is_sha256_hex(
            "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
        ));
        assert!(!is_sha256_hex("abc"));
    }
}
