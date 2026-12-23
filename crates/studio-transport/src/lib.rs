//! 共享 host 控制端点传输。
//!
//! 端点命名与 `studio-cli` / `studio-host` 保持一致：
//! - Unix：`<runtime>/<instance>.sock`（默认 `/tmp/ai3d-studio-<uid>/<instance>.sock` 或 `$XDG_RUNTIME_DIR/ai3d-studio/<instance>.sock`）；
//! - Windows：`\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
//!
//! 同步 NDJSON 请求用于 MCP `host_call` 与 CLI/SDK 转发；异步 host/CLI 各自保留 tokio 传输。

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::time::Duration;

/// 解析后的端点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    Unix { path: PathBuf },
    NamedPipe { name: String },
}

impl Endpoint {
    pub fn describe(&self) -> String {
        match self {
            Endpoint::Unix { path } => path.display().to_string(),
            Endpoint::NamedPipe { name } => name.clone(),
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Endpoint::Unix { .. } => "unix_socket",
            Endpoint::NamedPipe { .. } => "windows_named_pipe",
        }
    }
}

/// 判断是否为 Windows 命名管道字符串（`\\.\pipe\...` 或 `\\?\pipe\...`）。
pub fn is_named_pipe(raw: &str) -> bool {
    let s = raw.trim();
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

/// 将显式 `--endpoint` 字符串解析为端点；非管道字符串按 Unix socket 路径处理。
pub fn parse_endpoint(raw: &str) -> Endpoint {
    let trimmed = raw.trim();
    if is_named_pipe(trimmed) {
        Endpoint::NamedPipe {
            name: trimmed.to_string(),
        }
    } else {
        Endpoint::Unix {
            path: PathBuf::from(trimmed),
        }
    }
}

/// 清洗 Windows 用户名：小写字母数字，其余转 `-`（与 host/CLI 一致）。
pub fn sanitize_pipe_component(name: &str) -> String {
    let mapped: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    if mapped.trim_matches('-').is_empty() {
        "user".to_string()
    } else {
        mapped
    }
}

/// 构造 Windows 命名管道名：`\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
pub fn named_pipe_name(user: &str, instance: &str) -> String {
    let inst: String = instance
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    let inst = if inst.is_empty() {
        "default".to_string()
    } else {
        inst
    };
    format!(
        r"\\.\pipe\ai3d-studio-{}-{}",
        sanitize_pipe_component(user),
        inst
    )
}

/// Unix 运行目录：`STUDIO_RUNTIME_DIR` > `XDG_RUNTIME_DIR/ai3d-studio` > `/tmp/ai3d-studio-<uid>`。
#[cfg(unix)]
pub fn runtime_dir() -> PathBuf {
    if let Ok(v) = std::env::var("STUDIO_RUNTIME_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("XDG_RUNTIME_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v).join("ai3d-studio");
        }
    }
    let uid = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find_map(|l| {
                l.strip_prefix("Uid:")
                    .and_then(|r| r.split_whitespace().next()?.parse::<u32>().ok())
            })
        })
        .unwrap_or(1000);
    PathBuf::from(format!("/tmp/ai3d-studio-{uid}"))
}

#[cfg(not(unix))]
pub fn runtime_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(base).join("AI-3D-Studio").join("run")
}

/// 默认端点解析（显式参数 > `STUDIO_ENDPOINT` > `<runtime>/<instance>.sock` / Windows 管道）。
pub fn resolve_endpoint(instance: &str) -> Endpoint {
    if let Ok(raw) = std::env::var("STUDIO_ENDPOINT") {
        if !raw.trim().is_empty() {
            return parse_endpoint(&raw);
        }
    }
    #[cfg(unix)]
    {
        Endpoint::Unix {
            path: runtime_dir().join(format!("{instance}.sock")),
        }
    }
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_string());
        Endpoint::NamedPipe {
            name: named_pipe_name(&user, instance),
        }
    }
}

/// 通过端点发送一行 NDJSON 请求并读取一行响应。超时在 Unix 上强制，Windows 同步打开沿用系统管道默认行为。
pub fn roundtrip_ndjson(
    endpoint: &str,
    request_line: &str,
    timeout: Duration,
) -> std::io::Result<String> {
    match parse_endpoint(endpoint) {
        Endpoint::Unix { path } => roundtrip_unix(path, request_line, timeout),
        Endpoint::NamedPipe { name } => roundtrip_pipe(&name, request_line, timeout),
    }
}

#[cfg(unix)]
fn roundtrip_unix(path: PathBuf, request_line: &str, timeout: Duration) -> std::io::Result<String> {
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(&path)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(request_line.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if line.trim().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "empty response from host",
        ));
    }
    Ok(line)
}

#[cfg(not(unix))]
fn roundtrip_unix(
    _path: PathBuf,
    _request_line: &str,
    _timeout: Duration,
) -> std::io::Result<String> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Unix domain socket not supported on this platform",
    ))
}

#[cfg(windows)]
fn roundtrip_pipe(name: &str, request_line: &str, timeout: Duration) -> std::io::Result<String> {
    use std::fs::OpenOptions;
    use std::thread;
    let deadline = std::time::Instant::now() + timeout;
    let mut file = loop {
        match OpenOptions::new().read(true).write(true).open(name) {
            Ok(f) => break f,
            Err(e)
                if std::time::Instant::now() < deadline
                    && e.kind() == std::io::ErrorKind::NotFound =>
            {
                thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    };
    file.write_all(request_line.as_bytes())?;
    file.write_all(b"\n")?;
    file.flush()?;
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    if line.trim().is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "empty response from host",
        ));
    }
    Ok(line)
}

#[cfg(not(windows))]
fn roundtrip_pipe(_name: &str, _request_line: &str, _timeout: Duration) -> std::io::Result<String> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Windows named pipe not supported on this platform",
    ))
}

// keep Read import used on Unix/Windows for pipe/file APIs in future; explicitly avoid warning
#[allow(dead_code)]
fn _assert_read_trait<R: Read>(_r: R) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unix_and_windows_endpoints() {
        assert!(is_named_pipe(r"\\.\pipe\ai3d-studio-user-default"));
        assert!(is_named_pipe(r"\\?\pipe\x"));
        assert!(!is_named_pipe("/tmp/a.sock"));
        assert_eq!(parse_endpoint(" /tmp/a.sock ").kind(), "unix_socket");
        assert_eq!(
            parse_endpoint(r"\\.\pipe\ai3d-studio-Alice_99-x").kind(),
            "windows_named_pipe"
        );
        assert_eq!(
            named_pipe_name("Alice_99", "default"),
            r"\\.\pipe\ai3d-studio-alice-99-default"
        );
        assert_eq!(sanitize_pipe_component(" 张 三 "), "user");
    }

    #[cfg(unix)]
    #[test]
    fn unix_roundtrip_and_timeout() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!(
            "studio-transport-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let sock = dir.join("h.sock");
        let listener = UnixListener::bind(&sock).unwrap();
        let th = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut line = String::new();
            std::io::BufReader::new(s.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
            s.write_all(
                format!(
                    "{}\n",
                    serde_json::json!({"ok": true, "result": {"echo": v["method"]}})
                )
                .as_bytes(),
            )
            .unwrap();
            std::thread::sleep(Duration::from_millis(300));
        });
        let line = roundtrip_ndjson(
            sock.to_str().unwrap(),
            r#"{"method":"hello"}"#,
            Duration::from_secs(2),
        )
        .unwrap();
        let v: serde_json::Value = serde_json::from_str(line.trim()).unwrap();
        assert_eq!(v["result"]["echo"], "hello");
        // 第二个请求在 server 睡眠期间读超时，必须返回错误而不是挂死
        let timeout = roundtrip_ndjson(
            sock.to_str().unwrap(),
            r#"{"method":"x"}"#,
            Duration::from_millis(50),
        );
        assert!(timeout.is_err());
        let _ = th.join();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn windows_pipe_transport_is_compiled_and_has_expected_name() {
        let name = named_pipe_name("User", "default");
        assert!(name.starts_with(r"\\.\pipe\ai3d-studio-"));
        assert!(parse_endpoint(&name).kind() == "windows_named_pipe");
    }
}
