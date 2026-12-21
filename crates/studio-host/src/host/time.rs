//! UTC RFC3339 时间戳辅助（`Z` 后缀），与协议时间约定一致。
//!
//! 使用纯 Rust 的公历换算而非平台 `gmtime_r`：Linux / Windows 输出一致，
//! 避免 Windows 分支退化为 1970-01-01T00:00:00Z。

use std::time::SystemTime;

/// 当前 UTC 时间，RFC3339 字符串（`YYYY-MM-DDTHH:MM:SSZ`）。
pub fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    crate::assets::time::rfc3339(secs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn now_is_not_epoch_and_has_expected_shape() {
        let now = now_rfc3339();
        assert_ne!(now, "1970-01-01T00:00:00Z");
        assert_eq!(now.len(), 20, "RFC3339 秒级 UTC 长度应为 20: {now}");
        assert!(now.ends_with('Z'));
    }

    #[test]
    fn rfc3339_known_timestamp_cross_platform() {
        assert_eq!(
            crate::assets::time::rfc3339(1_797_858_130),
            "2026-12-21T13:02:10Z"
        );
    }
}
