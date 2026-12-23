//! 只读订阅客户端：连接 studiod 本地 IPC，发 `hello` + `subscribe`，后台
//! 读线程把事件压入 [`LatestMailbox`]。不发送任何会改动会话的命令。
//!
//! 连接、握手与后台读取全部发生在读线程自己的 tokio 当前线程运行时内，避免
//! 把 IO 句柄跨运行时迁移导致注册被注销。读循环每 300ms `timeout` 轮询
//! `stop` 标志；超时边界丢弃挂起的异步读以实现取消，线程在一个轮询周期内
//! 退出。`disconnect()` 置位 `stop` 后 `join` 读线程，不再分离线程，避免
//! Windows 命名管道阻塞读取泄漏线程 / 句柄。握手与后台读共用同一个持久
//! `BufReader`，避免读预取缓冲在握手结束后被丢弃而丢失事件字节。

use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{json, Value};
use studio_protocol::{
    SessionSnapshot, SubscribeResult, SubscriptionEventEnvelope, PROTOCOL_VERSION,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};

use crate::model::LatestMailbox;

/// 连接 / 订阅错误（直接可展示的中文原因）。
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct ViewerError(pub String);

impl From<io::Error> for ViewerError {
    fn from(e: io::Error) -> Self {
        Self(format!("IPC IO 错误: {e}"))
    }
}

/// 握手响应超时。
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// 后台读循环轮询 `stop` 标志的间隔；超时即丢弃挂起的异步读以便取消。
const READ_POLL: Duration = Duration::from_millis(300);

#[cfg(unix)]
type AsyncStream = tokio::net::UnixStream;
#[cfg(windows)]
type AsyncStream = tokio::net::windows::named_pipe::NamedPipeClient;
#[cfg(not(any(unix, windows)))]
type AsyncStream = std::convert::Infallible;

async fn connect_stream(endpoint: &str) -> Result<AsyncStream, ViewerError> {
    #[cfg(unix)]
    {
        AsyncStream::connect(endpoint)
            .await
            .map_err(|e| ViewerError(format!("连接 Unix socket `{endpoint}` 失败: {e}")))
    }
    #[cfg(windows)]
    {
        tokio::net::windows::named_pipe::ClientOptions::new()
            .open(endpoint)
            .map_err(|e| ViewerError(format!("连接命名管道 `{endpoint}` 失败: {e}")))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(ViewerError("当前平台不支持本机 IPC".into()))
    }
}

async fn send_line<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    value: &Value,
) -> Result<(), ViewerError> {
    let line = serde_json::to_string(value).map_err(|e| ViewerError(format!("序列化失败: {e}")))?;
    writer.write_all(line.as_bytes()).await?;
    writer.write_all(b"\n").await?;
    writer.flush().await?;
    Ok(())
}

async fn read_json<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    timeout: Duration,
) -> Result<Value, ViewerError> {
    let mut buf = String::new();
    loop {
        match tokio::time::timeout(timeout, reader.read_line(&mut buf)).await {
            Err(_) => return Err(ViewerError("等待服务端响应超时".into())),
            Ok(Ok(0)) => return Err(ViewerError("连接在握手期间被服务端关闭".into())),
            Ok(Ok(_)) => {
                let line = buf.trim();
                if line.is_empty() {
                    buf.clear();
                    continue;
                }
                return serde_json::from_str(line)
                    .map_err(|e| ViewerError(format!("响应不是合法 JSON: {e}")));
            }
            Ok(Err(e)) => return Err(ViewerError(format!("读取响应失败: {e}"))),
        }
    }
}

async fn wait_ok_response<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    expected_request_id: &str,
    timeout: Duration,
) -> Result<Value, ViewerError> {
    let v = read_json(reader, timeout).await?;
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

fn next_request_id(prefix: &str, serial: u64, counter: u64) -> String {
    format!("req-viewer-{prefix}-{serial}-{counter}")
}

async fn handshake<R, W>(
    reader: &mut BufReader<R>,
    writer: &mut W,
    session_id: &str,
    serial: u64,
) -> Result<SubscribeResult, ViewerError>
where
    R: AsyncRead + Unpin,
    W: AsyncWriteExt + Unpin,
{
    let hello_id = next_request_id("hello", serial, 1);
    send_line(
        writer,
        &json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": hello_id,
            "method": "hello",
            "params": {"client_protocol_version": PROTOCOL_VERSION, "client_name": "studio-viewer"}
        }),
    )
    .await?;
    let _hello = wait_ok_response(reader, &hello_id, HANDSHAKE_TIMEOUT).await?;

    let sub_id = next_request_id("sub", serial, 2);
    send_line(
        writer,
        &json!({
            "protocol_version": PROTOCOL_VERSION,
            "request_id": sub_id,
            "session_id": session_id,
            "method": "subscribe",
            "params": {"topics": ["state", "frame", "fault"], "include_latest": true}
        }),
    )
    .await?;
    let sub_resp = wait_ok_response(reader, &sub_id, HANDSHAKE_TIMEOUT).await?;
    let result_value = sub_resp
        .get("result")
        .cloned()
        .ok_or_else(|| ViewerError("subscribe 响应缺少 result".into()))?;
    let sub: SubscribeResult = serde_json::from_value(result_value)
        .map_err(|e| ViewerError(format!("subscribe 结果解析失败: {e}")))?;

    Ok(sub)
}

/// 已建立的会话订阅。Drop 时通知读线程退出；后台会话不受影响。
pub struct ViewerClient {
    mailbox: Arc<LatestMailbox>,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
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
        if let Some(handle) = self.reader.take() {
            // 读循环每 READ_POLL 超时轮询 stop 标志；挂起的异步读在超时边界
            // 被丢弃，线程随即退出。join 等待其收尾，不分离线程。
            let _ = handle.join();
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
pub fn resolve_endpoint(
    explicit: Option<&str>,
    discovery_path: Option<&std::path::Path>,
) -> Result<String, ViewerError> {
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
        let ver = v
            .get("protocol_version")
            .and_then(Value::as_u64)
            .unwrap_or(0);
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
    Err(ViewerError(
        "未提供 studiod 端点（--endpoint 或 --discovery）".into(),
    ))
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

    let mailbox = Arc::new(LatestMailbox::new());
    let stop = Arc::new(AtomicBool::new(false));
    // 握手结果经该通道从读线程回传；握手失败时把错误交给调用方。
    let (tx, rx) = std::sync::mpsc::channel::<Result<SubscribeResult, ViewerError>>();

    let endpoint_owned = endpoint.to_string();
    let session_id_owned = session_id.to_string();
    let mailbox_thread = mailbox.clone();
    let stop_thread = stop.clone();
    let reader = std::thread::Builder::new()
        .name("studio-viewer-sub-reader".into())
        .spawn(move || {
            let mailbox = mailbox_thread;
            let stop = stop_thread;
            let endpoint = endpoint_owned;
            let session_id = session_id_owned;
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = tx.send(Err(ViewerError(format!("创建订阅读线程运行时失败: {e}"))));
                    mailbox.close("订阅读线程运行时创建失败");
                    return;
                }
            };
            rt.block_on(async move {
                let stream = match connect_stream(&endpoint).await {
                    Ok(stream) => stream,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let (read_half, mut write_half) = tokio::io::split(stream);
                let mut reader = BufReader::new(read_half);
                let sub = match handshake(&mut reader, &mut write_half, &session_id, serial).await {
                    Ok(sub) => sub,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                if let Some(latest) = sub.latest.clone() {
                    mailbox.seed_state(latest);
                }
                drop(write_half);
                let _ = tx.send(Ok(sub));

                // 后台读循环：与握手共用同一个持久 BufReader。
                let mut buf = String::new();
                loop {
                    if stop.load(Ordering::SeqCst) {
                        mailbox.close("本地观察窗口断开订阅");
                        break;
                    }
                    match tokio::time::timeout(READ_POLL, reader.read_line(&mut buf)).await {
                        Err(_) => continue,
                        Ok(Ok(0)) => {
                            mailbox.close("服务端关闭了订阅连接");
                            break;
                        }
                        Ok(Ok(_)) => {
                            let line = buf.trim();
                            if line.is_empty() {
                                buf.clear();
                                continue;
                            }
                            match serde_json::from_str::<SubscriptionEventEnvelope>(line) {
                                Ok(ev) => mailbox.publish(ev),
                                Err(e) => mailbox.close(format!("订阅事件解析失败: {e}")),
                            }
                        }
                        Ok(Err(e)) => {
                            mailbox.close(format!("订阅读线程 IO 错误: {e}"));
                            break;
                        }
                    }
                    buf.clear();
                }
            });
        })
        .map_err(|e| ViewerError(format!("启动订阅读线程失败: {e}")))?;

    let sub = rx
        .recv()
        .map_err(|_| ViewerError("订阅读线程在握手前退出".into()))??;

    Ok(ViewerClient {
        mailbox,
        stop,
        reader: Some(reader),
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
