//! 命令通道传输层：NDJSON 请求 / 响应收发。
//!
//! * Unix：Unix domain socket；
//! * Windows：命名管道（`cfg(windows)` 分支；本仓库 Linux 开发环境不编译该分支）。
//!
//! 帧为 UTF-8 NDJSON：一行一条 JSON，`\n` 结尾，单行 ≤ 65536 字节。
//! 本层只负责字节流与信封匹配；版本校验、错误分类与安全重试在 client 层。

use std::fmt;
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
#[cfg(unix)]
use tokio::net::UnixStream;

use studio_protocol::envelope::ResponseEnvelope;
use studio_protocol::ids::RequestId;

use crate::endpoint::Endpoint;

/// 原始字节流（按平台分别封装）。
pub enum RawStream {
    #[cfg(unix)]
    Unix(UnixStream),
    #[cfg(windows)]
    Windows(tokio::net::windows::named_pipe::NamedPipeClient),
}

impl AsyncRead for RawStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            RawStream::Unix(s) => Pin::new(s).poll_read(cx, buf),
            #[cfg(windows)]
            RawStream::Windows(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for RawStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            #[cfg(unix)]
            RawStream::Unix(s) => Pin::new(s).poll_write(cx, buf),
            #[cfg(windows)]
            RawStream::Windows(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            RawStream::Unix(s) => Pin::new(s).poll_flush(cx),
            #[cfg(windows)]
            RawStream::Windows(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            #[cfg(unix)]
            RawStream::Unix(s) => Pin::new(s).poll_shutdown(cx),
            #[cfg(windows)]
            RawStream::Windows(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

impl RawStream {
    async fn connect(ep: &Endpoint) -> std::io::Result<Self> {
        match ep {
            #[cfg(unix)]
            Endpoint::Unix { path } => Ok(RawStream::Unix(UnixStream::connect(path).await?)),
            #[cfg(windows)]
            Endpoint::NamedPipe { name } => {
                let client = tokio::net::windows::named_pipe::ClientOptions::new().open(name)?;
                Ok(RawStream::Windows(client))
            }
            other => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("端点类型与当前平台不匹配: {}", other.describe()),
            )),
        }
    }
}

/// 读取阶段失败分类。
#[derive(Debug)]
pub enum ReadError {
    /// 等待响应超时。
    Timeout,
    /// 对端关闭连接（0 字节）。
    Closed,
    /// 底层 IO 错误。
    Io(std::io::Error),
    /// 响应信封格式无法解析（连续无法识别的行已按容错跳过）。
    Malformed(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReadError::Timeout => write!(f, "等待响应超时"),
            ReadError::Closed => write!(f, "连接已被对端关闭"),
            ReadError::Io(e) => write!(f, "IO 错误: {e}"),
            ReadError::Malformed(m) => write!(f, "响应格式错误: {m}"),
        }
    }
}

/// 一条已建立的命令通道连接。
pub struct Connection {
    inner: BufReader<RawStream>,
}

impl Connection {
    /// 按端点建立连接，整体受 `timeout` 约束。
    pub async fn connect(ep: &Endpoint, timeout: Duration) -> std::io::Result<Self> {
        let stream = tokio::time::timeout(timeout, RawStream::connect(ep))
            .await
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::TimedOut, "连接后台服务超时")
            })??;
        Ok(Self {
            inner: BufReader::new(stream),
        })
    }

    /// 写入一行 NDJSON（信封 JSON + `\n` 帧分隔符）。
    pub async fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        let w = self.inner.get_mut();
        w.write_all(line.as_bytes()).await?;
        w.write_all(b"\n").await?;
        w.flush().await?;
        Ok(())
    }

    /// 读取一行（带超时）。返回读到的字节数；0 表示对端关闭。
    pub async fn read_line(&mut self, buf: &mut String) -> std::io::Result<usize> {
        buf.clear();
        self.inner.read_line(buf).await
    }

    /// 读取并按 `request_id` 匹配响应信封。
    ///
    /// 订阅事件行（`subscription_id` / `topic`）与无法识别的行按容错规则跳过；
    /// 超时、连接关闭或 IO 错误以 [`ReadError`] 返回。
    pub async fn read_response(
        &mut self,
        want: &RequestId,
        timeout: Duration,
    ) -> Result<ResponseEnvelope, ReadError> {
        let mut line = String::new();
        loop {
            let n = match tokio::time::timeout(timeout, self.read_line(&mut line)).await {
                Ok(Ok(0)) => return Err(ReadError::Closed),
                Ok(Ok(n)) => n,
                Ok(Err(e)) => return Err(ReadError::Io(e)),
                Err(_) => return Err(ReadError::Timeout),
            };
            let trimmed = line[..n].trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            let value: Value = match serde_json::from_str(&trimmed) {
                Ok(v) => v,
                Err(_) => continue,
            };
            // 订阅事件信封：无 request_id / ok 字段，有 subscription_id 或 topic。
            let is_event = value.get("subscription_id").is_some()
                || (value.get("topic").is_some() && value.get("request_id").is_none());
            if is_event {
                continue;
            }
            let envelope: ResponseEnvelope = match serde_json::from_value(value) {
                Ok(e) => e,
                Err(_) => {
                    return Err(ReadError::Malformed(
                        "JSON 行形似响应信封但无法解析为 ResponseEnvelope".to_string(),
                    ))
                }
            };
            if envelope.request_id != *want {
                continue;
            }
            return Ok(envelope);
        }
    }
}
