//! 工作进程管理：拉起 Node worker、排空 stdout 协议事件与 stderr 诊断日志。
//!
//! 通道约定（对齐协议 §11 与 04 worker README）：
//! - 协议消息走 worker **stdout**，一行一条 NDJSON；
//! - 浏览器 / Vite / 引擎诊断走 **stderr**，持续排空到会话日志，不污染协议流；
//! - host 经 stdin 发送 `WorkerCommandEnvelope`，`seq` 单调递增，用于配对完成事件。
//!
//! 默认启动命令：`node workers/humanoit/worker.mjs --session-id <id>
//! --generation <n> --run-dir <dir>`；`--worker-command` 可覆盖（测试 / 开发用）。

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{mpsc, Mutex};

use studio_protocol::{
    WorkerCommand, WorkerCommandEnvelope, WorkerEventEnvelope, WORKER_MAX_LINE_BYTES,
};

use super::diagnostics::Diagnostics;

/// 工作进程句柄。
pub struct WorkerProcess {
    pid: u32,
    stdin: Mutex<Option<ChildStdin>>,
    child: Mutex<Option<Child>>,
    seq: AtomicU64,
    run_dir: PathBuf,
}

/// 启动参数。
pub struct WorkerSpawnArgs {
    pub session_id: String,
    pub generation: u32,
    pub run_dir: PathBuf,
    /// 覆盖启动命令（argv[0..]）；`None` 用默认 node worker。
    pub worker_command: Option<Vec<String>>,
}

impl WorkerProcess {
    /// 拉起工作进程并开始排空两条流。事件写入给定通道。
    pub fn spawn(
        args: WorkerSpawnArgs,
        diagnostics: Arc<Diagnostics>,
        events_tx: mpsc::Sender<WorkerEventEnvelope>,
    ) -> std::io::Result<Arc<Self>> {
        let argv = args
            .worker_command
            .unwrap_or_else(default_worker_argv);
        let program = argv
            .first()
            .cloned()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "worker 命令为空"))?;
        let rest = &argv[1..];

        let mut command = Command::new(program);
        command
            .args(rest)
            .arg("--session-id")
            .arg(&args.session_id)
            .arg("--generation")
            .arg(args.generation.to_string())
            .arg("--run-dir")
            .arg(&args.run_dir)
            .env("HUMANOIT_SESSION_ID", &args.session_id)
            .env("HUMANOIT_GENERATION", args.generation.to_string())
            .env("HUMANOIT_RUN_DIR", &args.run_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(false);

        let mut child = command.spawn()?;
        let pid = child.id().unwrap_or(0);

        // stdout：协议事件流。
        if let Some(stdout) = child.stdout.take() {
            let tx = events_tx.clone();
            let diag = diagnostics.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stdout);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            if trimmed.len() > WORKER_MAX_LINE_BYTES as usize {
                                let _ = diag.append_stderr("worker 事件行超过单行上限，已丢弃");
                                continue;
                            }
                            match serde_json::from_str::<WorkerEventEnvelope>(trimmed) {
                                Ok(envelope) => {
                                    if tx.send(envelope).await.is_err() {
                                        break;
                                    }
                                }
                                Err(err) => {
                                    let _ = diag.append_stderr(&format!(
                                        "worker 事件解析失败: {err}: {trimmed}"
                                    ));
                                }
                            }
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        // stderr：诊断日志，持续排空到会话日志文件。
        if let Some(stderr) = child.stderr.take() {
            let diag = diagnostics.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) => break,
                        Ok(_) => {
                            let _ = diag.append_stderr(line.trim_end());
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        let stdin = child.stdin.take();
        let worker = Arc::new(Self {
            pid,
            stdin: Mutex::new(stdin),
            child: Mutex::new(Some(child)),
            seq: AtomicU64::new(0),
            run_dir: args.run_dir,
        });
        Ok(worker)
    }

    /// worker PID。
    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// 运行目录。
    pub fn run_dir(&self) -> &Path {
        &self.run_dir
    }

    /// 预留下一条命令序号（供调用方在写入前登记待配对映射，避免极快响应竞态）。
    pub fn reserve_seq(&self) -> u64 {
        self.seq.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// 发送命令到 worker stdin，返回命令序号（用于配对完成事件）。
    pub async fn send_command(&self, command: WorkerCommand) -> std::io::Result<u64> {
        let seq = self.reserve_seq();
        self.send_command_with_seq(seq, command).await
    }

    /// 按已预留的序号发送命令。
    pub async fn send_command_with_seq(&self, seq: u64, command: WorkerCommand) -> std::io::Result<u64> {
        let envelope = WorkerCommandEnvelope { seq, command };
        let line = serde_json::to_string(&envelope)?;
        let mut guard = self.stdin.lock().await;
        let stdin = guard.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "worker stdin 已关闭")
        })?;
        stdin.write_all(line.as_bytes()).await?;
        stdin.write_all(b"\n").await?;
        stdin.flush().await?;
        Ok(seq)
    }

    /// 请求 worker 退出并等待子进程回收；超时后强制终止。
    pub async fn shutdown(&self, timeout: std::time::Duration) -> std::io::Result<()> {
        // 先发送 shutdown 命令。
        let _ = self
            .send_command(WorkerCommand::Shutdown(Default::default()))
            .await;

        let mut guard = self.child.lock().await;
        let Some(child) = guard.as_mut() else {
            return Ok(());
        };
        match tokio::time::timeout(timeout, child.wait()).await {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(err)) => Err(err),
            Err(_) => {
                // 超时未退出：强制终止（仅本会话子进程）。
                let _ = child.start_kill();
                let _ = child.wait().await;
                Ok(())
            }
        }
    }

    /// 子进程是否仍在运行。
    pub fn is_alive(&self) -> bool {
        let Ok(mut guard) = self.child.try_lock() else {
            return false;
        };
        match guard.as_mut() {
            Some(child) => child.try_wait().map(|o| o.is_none()).unwrap_or(true),
            None => false,
        }
    }
}

/// 默认 worker 启动命令（node + 仓库内 worker.mjs）。
fn default_worker_argv() -> Vec<String> {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = manifest.ancestors().nth(2).unwrap_or(manifest);
    let worker = repo.join("workers").join("humanoit").join("worker.mjs");
    vec!["node".to_string(), worker.display().to_string()]
}

/// 把 `--worker-command` 字符串拆成 argv（简单按空白切分，不做 shell 展开）。
pub fn split_worker_command(raw: &str) -> Vec<String> {
    raw.split_whitespace().map(|s| s.to_string()).collect()
}
