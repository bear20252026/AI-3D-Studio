//! 本机 IPC 传输层：Unix 域套接字 / Windows 命名管道。
//!
//! 安全约定：
//! - 仅当前登录用户本机访问，**不监听公网 / TCP**；
//! - Unix socket 文件权限 `0600`；运行目录权限 `0700`；
//! - Windows 管道默认安全属性限定当前用户（真实 ACL / 多用户行为未在
//!   Windows 真机验证，见 `host/README.md` 未测项）；
//! - 内部如需临时端口只绑定 `127.0.0.1:0`，并由 worker 报告，不使用固定老端口。

use std::io;
use std::path::PathBuf;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};

#[cfg(unix)]
use tokio::net::UnixListener;

#[cfg(windows)]
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

use super::config::Endpoint;

/// 监听器（按平台枚举）。
pub enum Listener {
    #[cfg(unix)]
    Unix(UnixListener),
    #[cfg(windows)]
    Pipe {
        name: String,
        options: ServerOptions,
    },
}

/// 一条已接受的控制连接（读 / 写半通道分离）。
pub enum Connection {
    #[cfg(unix)]
    Unix {
        reader: BufReader<ReadHalf<tokio::net::UnixStream>>,
        writer: WriteHalf<tokio::net::UnixStream>,
    },
    #[cfg(windows)]
    Pipe {
        reader: BufReader<ReadHalf<NamedPipeServer>>,
        writer: WriteHalf<NamedPipeServer>,
    },
}

impl Listener {
    /// 按端点绑定监听器。
    pub fn bind(endpoint: &Endpoint) -> io::Result<Self> {
        match endpoint {
            Endpoint::Unix(path) => Self::bind_unix(path),
            Endpoint::NamedPipe(name) => Self::bind_pipe(name),
        }
    }

    #[cfg(unix)]
    fn bind_unix(path: &PathBuf) -> io::Result<Self> {
        // 清理可能残留的陈旧 socket 文件；存活服务持有的 socket 不会被这里误删
        // （启动锁已在更上层完成双开检测）。
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path)?;
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        Ok(Listener::Unix(listener))
    }

    #[cfg(windows)]
    fn bind_pipe(name: &str) -> io::Result<Self> {
        // 命名管道由 ServerOptions 按需创建；默认安全描述符限定当前用户。
        // 注意：Windows 真机 ACL 行为未验证（见 README 未测项）。
        let options = ServerOptions::new();
        // 触发一次创建以尽早暴露端点占用类错误。
        let _ = options.create(name)?;
        Ok(Listener::Pipe {
            name: name.to_string(),
            options,
        })
    }

    #[cfg(not(unix))]
    fn bind_unix(_path: &PathBuf) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "当前平台不支持 Unix socket",
        ))
    }

    #[cfg(not(windows))]
    fn bind_pipe(_name: &str) -> io::Result<Self> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "当前平台不支持命名管道",
        ))
    }

    /// 接受下一条连接。
    pub async fn accept(&mut self) -> io::Result<Connection> {
        match self {
            #[cfg(unix)]
            Listener::Unix(listener) => {
                let (stream, _addr) = listener.accept().await?;
                let (read, write) = tokio::io::split(stream);
                Ok(Connection::Unix {
                    reader: BufReader::new(read),
                    writer: write,
                })
            }
            #[cfg(windows)]
            Listener::Pipe { name, options } => {
                let server = options.create(name)?;
                server.connect().await?;
                let (read, write) = tokio::io::split(server);
                Ok(Connection::Pipe {
                    reader: BufReader::new(read),
                    writer: write,
                })
            }
            #[cfg(not(any(unix, windows)))]
            _ => Err(io::Error::new(io::ErrorKind::Unsupported, "无可用传输")),
        }
    }

    /// 端点展示串。
    pub fn endpoint_display(&self) -> String {
        match self {
            #[cfg(unix)]
            Listener::Unix(l) => l
                .local_addr()
                .ok()
                .and_then(|a| a.as_pathname().map(|p| p.display().to_string()))
                .unwrap_or_default(),
            #[cfg(windows)]
            Listener::Pipe { name, .. } => name.clone(),
            #[cfg(not(any(unix, windows)))]
            _ => String::new(),
        }
    }
}

impl Connection {
    /// 读取一行 NDJSON；`Ok(false)` 表示对端 EOF。
    pub async fn read_line(&mut self, buf: &mut String) -> io::Result<bool> {
        buf.clear();
        let n = match self {
            #[cfg(unix)]
            Connection::Unix { reader, .. } => reader.read_line(buf).await?,
            #[cfg(windows)]
            Connection::Pipe { reader, .. } => reader.read_line(buf).await?,
            #[cfg(not(any(unix, windows)))]
            _ => return Err(io::Error::new(io::ErrorKind::Unsupported, "无可用连接")),
        };
        Ok(n > 0)
    }

    /// 写入一行 NDJSON（带换行并 flush）。
    pub async fn write_line(&mut self, line: &str) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Connection::Unix { writer, .. } => {
                writer.write_all(line.as_bytes()).await?;
                writer.write_all(b"\n").await?;
                writer.flush().await
            }
            #[cfg(windows)]
            Connection::Pipe { writer, .. } => {
                writer.write_all(line.as_bytes()).await?;
                writer.write_all(b"\n").await?;
                writer.flush().await
            }
            #[cfg(not(any(unix, windows)))]
            _ => Err(io::Error::new(io::ErrorKind::Unsupported, "无可用连接")),
        }
    }

    /// 连接对端是否为本机（控制通道只接受本机连接）。
    pub fn is_local(&self) -> bool {
        true
    }
}
