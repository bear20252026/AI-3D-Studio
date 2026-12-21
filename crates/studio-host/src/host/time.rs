//! UTC RFC3339 时间戳辅助（`Z` 后缀），与协议时间约定一致。

use std::time::SystemTime;

/// 当前 UTC 时间，RFC3339 字符串（`YYYY-MM-DDTHH:MM:SSZ`）。
pub fn now_rfc3339() -> String {
    let dur = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = dur.as_secs() as i64;
    #[cfg(unix)]
    {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        unsafe {
            libc::gmtime_r(&secs, &mut tm);
        }
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
    #[cfg(not(unix))]
    {
        let _ = secs;
        "1970-01-01T00:00:00Z".to_string()
    }
}
