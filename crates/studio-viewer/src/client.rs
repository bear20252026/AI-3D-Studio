//! 只读订阅客户端：连接 studiod 本地 IPC，发 `hello` + `subscribe`，后台
//! 读线程把事件压入 [`LatestMailbox`]。不发送任何会改动会话的命令。

use std::io::{self, BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use studio_protocol::{SessionSnapshot, SubscribeResult, SubscriptionEventEnvelope, PROTOCOL_VERSION};

use crate::model::LatestMailbox;

/// 连接 / 订阅错误（直接可展示的中文原因）。
#[derive(Debug, Clone, thiserror::Error)]
pub struct ViewerError(pub String);

impl std::fmt::Display for ViewerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl From<io::Error> for ViewerError {
    fn from(e: io::Error) -> Self {
        Self(format!("IPC IO 错误: {e}"))
    }
}

type BoxRead = Box<dyn BufRead + Send>;
type BoxWrite = Box<dyn Write + Send>;

struct Wire {
    reader: BoxRead,
    writer: BoxWrite,
}

impl Wire {
    fn send(&mut self, value: &Value) -> Result<(), ViewerError> {
        let line = serde_json::to_string(value).map_err(|e| ViewerError(format!("序列化失败: {e}")))?;
        self.writer.write_all(line.as_bytes())?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()?;
        Ok(())
    }

    fn read_json(&mut self, timeout: Duration) -> Result<Value, ViewerError> {
        let deadline = Instant::now() + timeout;
        let mut buf = String::new();
        loop {
            match self.reader.read_line(&mut buf) {
                Ok(0) => return Err(ViewerError("连接在握手期间被服务端关闭".into())),
                Ok(_) => {
                    let line = buf.trim();
                    if line.is_empty() {
                        buf.clear();
                        continue;
                    }
                    return serde_json::from_str(line)
                        .map_err(|e| ViewerError(format!("响应不是合法 JSON: {e}")));
                }
                Err(e) if is_timeout(&e) => {
                    if Instant::now() >= deadline {
                        return Err(ViewerError("等待服务端握手响应超时".into()));
                    }
                    continue;
                }
                Err(e) => return Err(ViewerError(format!("读取握手响应失败: {e}"))),
            }
        }
    }
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

#[cfg(unix)]
fn open_wire(endpoint: &str) -> Result<Wire, ViewerError> {
    use std::os::unix::net::UnixStream;
    let stream = UnixStream::connect(endpoint)
        .map_err(|e| ViewerError(format!("连接 Unix socket `{endpoint}` 失败: {e}")))?;
    stream.set_read_timeout(Some(Duration::from_millis(300)))?;
    let writer = stream.try_clone()?;
    Ok(Wire {
        reader: Box::new(BufReader::new(stream)),
        writer: Box::new(writer),
    })
}

#[cfg(windows)]
fn open_wire(endpoint: &str) -> Result<Wire, ViewerError> {
    // Windows 命名管道（`\\.\pipe\...`）可用 std::fs::File 读写打开。
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(endpoint)
        .map_err(|e| ViewerError(format!("连接命名管道 `{endpoint}` 失败: {e}")))?;
    let writer = file.try_clone()?;
    Ok(Wire {
        reader: Box::new(BufReader::new(file)),
        writer: Box::new(writer),
    })
}

#[cfg(not(any(unix, windows)))]
fn open_wire(_endpoint: &str) -> Result<Wire, ViewerError> {
    Err(ViewerError("当前平台不支持本机 IPC".into()))
}

/// 已建立的会话订阅。Drop 时通知读线程退出；后台会话不受影响。
pub struct ViewerClient {
    mailbox: Arc<LatestMailbox>,
    stop: Arc<AtomicBool>,
    reader_handle: Option<JoinHandle<()>>,
    reconnect_counter: Arc<AtomicU64>,
    pub subscription_id: String,
}

impl ViewerClient {
    pub fn mailbox(&self) -> &Arc<LatestMailbox> {
        &self.mailbox
    }

    /// 订阅序号（每次新连接递增，供 UI 显示重连次数）。
    pub fn connection_serial(&self) -> u64 {
        self.reconnect_counter.load(Ordering::Relaxed)
    }

    /// 断开本地订阅连接（不向 studiod 发 stop；后台继续）。
    pub fn disconnect(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.reader_handle.take() {
            // Windows 阻塞读取无法被 stop 标志中断；分离线程，进程退出时由 OS 回收，
            // 避免关闭窗口后在 Drop/join 中永久挂起。Unix 侧有 300ms 读超时可安全 join。
            #[cfg(unix)]
            { let _ = h.join(); }
            #[cfg(not(unix))]
            { drop(h); }
        }
        self.mailbox.close("本地观察窗口断开订阅");
    }
}

impl Drop for ViewerClient {
    fn drop(&mut self) {
        self.disconnect();
    }
}

/// `--endpoint` 或发现文件 `<runtime>/<instance>.json` 提供者。
pub fn resolve_endpoint(explicit: Option<&str>, discovery_path: Option<&std::path::Path>) -> Result<String, ViewerError> {
    if let Some(ep) = explicit {
        if !ep.trim().is_empty() {
            return Ok(ep.trim().to_string());
        }
    }
    if let Some(path) = discovery_path {
        let text = std::fs::read_to_string(path)
            .map_err(|e| ViewerError(format!("读取发现文件 `{}` 失败: {e}", path.display())))?;
        let v: Value = serde_json::from_str(text.trim())
            .map_err(|e| ViewerError(format!("发现文件不是合法 JSON: {e}")))?;
        // 协议版本必须匹配当前观察窗口。
        let ver = v.get("protocol_version").and_then(Value::as_u64).unwrap_or(0);
        if ver != PROTOCOL_VERSION as u64 {
            return Err(ViewerError(format!(
                "发现文件协议版本 {ver} 与观察窗口 {PROTOCOL_VERSION} 不匹配，拒绝接管旧服务"
            )));
        }
        if let Some(ep) = v.get("endpoint").and_then(Value::as_str) {
            if !ep.trim().is_empty() {
                return Ok(ep.to_string());
            }
        }
    }
    Err(ViewerError("未提供 studiod 端点（--endpoint 或 --discovery）".into()))
}

fn next_request_id(prefix: &str, serial: u64, counter: u64) -> String {
    format!("req-viewer-{prefix}-{serial}-{counter}")
}

fn wait_ok_response(
    wire: &mut Wire,
    expected_request_id: &str,
    timeout: Duration,
) -> Result<Value, ViewerError> {
    let v = wire.read_json(timeout)?;
    let id = v.get("request_id").and_then(Value::as_str).unwrap_or("");
    if id != expected_request_id {
        return Err(ViewerError(format!(
            "握手响应 request_id 不匹配：期望 {expected_request_id}，收到 {id}"
        )));
    }
    if !v.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let err = v
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("未知错误");
        return Err(ViewerError(format!("studiod 拒绝请求：{err}")));
    }
    Ok(v)
}

/// 连接既有 studiod 会话并订阅 `state` / `frame` / `fault`。
///
/// 只发送 `hello` 和 `subscribe`；不调用 `open` / `motion` / `capture` / `stop`。
pub fn connect_viewer(
    endpoint: &str,
    session_id: &str,
    serial_counter: Arc<AtomicU64>,
) -> Result<ViewerClient, ViewerError> {
    let serial = serial_counter.fetch_add(1, Ordering::Relaxed) + 1;
    let mut wire = open_wire(endpoint)?;

    let hello_id = next_request_id("hello", serial, 1);
    wire.send(&json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": hello_id,
        "method": "hello",
        "params": {"client_protocol_version": PROTOCOL_VERSION, "client_name": "studio-viewer"}
    }))?;
    let _hello = wait_ok_response(&mut wire, &hello_id, Duration::from_secs(10))?;

    let sub_id = next_request_id("sub", serial, 2);
    wire.send(&json!({
        "protocol_version": PROTOCOL_VERSION,
        "request_id": sub_id,
        "session_id": session_id,
        "method": "subscribe",
        "params": {"topics": ["state", "frame", "fault"], "include_latest": true}
    }))?;
    let sub_resp = wait_ok_response(&mut wire, &sub_id, Duration::from_secs(10))?;
    let result_value = sub_resp
        .get("result")
        .cloned()
        .ok_or_else(|| ViewerError("subscribe 响应缺少 result".into()))?;
    let sub: SubscribeResult = serde_json::from_value(result_value)
        .map_err(|e| ViewerError(format!("subscribe 结果解析失败: {e}")))?;

    let mailbox = Arc::new(LatestMailbox::new());
    if let Some(latest) = sub.latest.clone() {
        mailbox.seed_state(latest);
    }
    // 某些服务端实现也可能把 latest 同时放进事件流；seed 后仍可正常覆盖。
    let stop = Arc::new(AtomicBool::new(false));
    let reader_mailbox = mailbox.clone();
    let reader_stop = stop.clone();
    let handle = std::thread::Builder::new()
        .name("studio-viewer-sub-reader".into())
        .spawn(move || {
            let mut reader = wire.reader;
            let mut buf = String::new();
            loop {
                if reader_stop.load(Ordering::SeqCst) {
                    reader_mailbox.close("本地观察窗口断开订阅");
                    break;
                }
                buf.clear();
                match reader.read_line(&mut buf) {
                    Ok(0) => {
                        reader_mailbox.close("服务端关闭了订阅连接");
                        break;
                    }
                    Ok(_) => {
                        let line = buf.trim();
                        if line.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<SubscriptionEventEnvelope>(line) {
                            Ok(ev) => reader_mailbox.publish(ev),
                            Err(e) => reader_mailbox.close(format!("订阅事件解析失败: {e}")),
                        }
                    }
                    Err(e) if is_timeout(&e) => continue,
                    Err(e) => {
                        reader_mailbox.close(format!("订阅读线程 IO 错误: {e}"));
                        break;
                    }
                }
            }
        })
        .map_err(|e| ViewerError(format!("启动订阅读线程失败: {e}")))?;

    Ok(ViewerClient {
        mailbox,
        stop,
        reader_handle: Some(handle),
        reconnect_counter: serial_counter,
        subscription_id: sub.subscription_id,
    })
}

/// 供 UI/测试直接检查的握手辅助：从响应 JSON 解析最新快照。
pub fn latest_from_response(value: &Value) -> Option<SessionSnapshot> {
    let v = value.get("result")?.get("latest")?.clone();
    if v.is_null() {
        return None;
    }
    serde_json::from_value(v).ok()
}