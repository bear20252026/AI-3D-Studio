//! 服务启动 / 监听 / 退出清理主流程与连接处理器。
//!
//! 连接按 NDJSON 逐行读取请求；响应按 `request_id` 返回。订阅连接在
//! `SubscribeResult` 之后由转发任务推送 `SubscriptionEventEnvelope`。

use std::sync::Arc;

use thiserror::Error;
use tokio::sync::mpsc;

use studio_protocol::{
    ErrorBody, ErrorCode, Method, RequestEnvelope, ResponseEnvelope, SubscriptionEventEnvelope,
    MAX_LINE_BYTES,
};

use super::config::HostConfig;
use super::discovery::Discovery;
use super::lock::StartupLock;
use super::rpc::fallback_request_id;
use super::state::ServiceInner;
use super::subscriptions::Subscription;
use super::transport::{Connection, Listener};
use super::Service;

/// 服务启动 / 运行错误。
#[derive(Debug, Error)]
pub enum RunError {
    #[error("启动锁错误: {0}")]
    Lock(#[from] super::lock::LockError),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("内部错误: {0}")]
    Internal(String),
}

/// 处理一条控制连接。
pub async fn handle_connection(svc: Service, mut conn: Connection) {
    let mut buf = String::new();
    loop {
        match conn.read_line(&mut buf).await {
            Ok(false) => break,
            Ok(true) => {}
            Err(_) => break,
        }
        let line = buf.trim().to_string();
        if line.is_empty() {
            continue;
        }
        if line.len() > MAX_LINE_BYTES as usize {
            let err = ErrorBody::new(ErrorCode::InvalidArgument, "请求行超过单行上限 65536 字节");
            let resp = ResponseEnvelope::failure(fallback_request_id(), err);
            let _ = conn
                .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                .await;
            continue;
        }
        let envelope: RequestEnvelope = match serde_json::from_str(&line) {
            Ok(e) => e,
            Err(_) => {
                let err = ErrorBody::new(ErrorCode::InvalidArgument, "畸形 JSON 请求");
                let resp = ResponseEnvelope::failure(fallback_request_id(), err);
                let _ = conn
                    .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                    .await;
                continue;
            }
        };

        if envelope.method == Method::Subscribe {
            match svc.dispatch_subscribe(envelope).await {
                Ok((resp, sub, rx)) => {
                    if conn
                        .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                        .await
                        .is_err()
                    {
                        svc.subs.unregister(&sub.id);
                        break;
                    }
                    // 转发任务持有连接；断开即退订。
                    tokio::spawn(async move {
                        forward_events(svc, sub, rx, conn).await;
                    });
                    break;
                }
                Err(err) => {
                    let resp = ResponseEnvelope::failure(fallback_request_id(), err);
                    let _ = conn
                        .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                        .await;
                }
            }
        } else {
            let resp = svc.dispatch(envelope).await;
            if conn
                .write_line(&serde_json::to_string(&resp).unwrap_or_default())
                .await
                .is_err()
            {
                break;
            }
        }
    }
}

async fn forward_events(
    svc: Service,
    sub: Arc<Subscription>,
    mut rx: mpsc::Receiver<SubscriptionEventEnvelope>,
    mut conn: Connection,
) {
    while let Some(event) = rx.recv().await {
        if conn
            .write_line(&serde_json::to_string(&event).unwrap_or_default())
            .await
            .is_err()
        {
            break;
        }
    }
    svc.subs.unregister(&sub.id);
}

/// 服务启动 / 监听 / 退出清理主流程。
pub async fn run(config: HostConfig) -> Result<(), RunError> {
    let service = ServiceInner::new(config.clone())?;

    let mut lock = StartupLock::acquire(&config.runtime_dir, &config.instance)?;
    let mut listener = Listener::bind(&config.endpoint)?;

    // 就绪握手完成：写发现文件（端点 / PID / 协议版本 / 会话数 / 启动时间）。
    let discovery = Discovery::new(config.endpoint.display(), 0);
    discovery.write(&config.runtime_dir, &config.instance)?;

    #[cfg(unix)]
    let mut sig_term =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).ok();
    #[cfg(unix)]
    let mut sig_int =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt()).ok();

    loop {
        tokio::select! {
            accepted = listener.accept() => {
                match accepted {
                    Ok(conn) => {
                        let svc = service.clone();
                        tokio::spawn(async move { handle_connection(svc, conn).await });
                    }
                    Err(_) => break,
                }
            }
            #[cfg(unix)]
            _ = async {
                if let Some(s) = sig_int.as_mut() { s.recv().await } else { std::future::pending().await }
            } => break,
            #[cfg(unix)]
            _ = async {
                if let Some(s) = sig_term.as_mut() { s.recv().await } else { std::future::pending().await }
            } => break,
        }
    }

    service.shutdown_service(&config, &mut lock).await;
    Ok(())
}
