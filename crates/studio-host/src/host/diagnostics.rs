//! 诊断落盘：worker stderr 持续排空到会话日志，故障记录写成结构化 JSON。
//!
//! 诊断内容不进入协议流；命令通道只传诊断文件路径。

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::json;

use super::time::now_rfc3339;

/// 会话诊断收集器。
#[derive(Debug)]
pub struct Diagnostics {
    run_dir: PathBuf,
    stderr_log: PathBuf,
    counter: AtomicU64,
}

impl Diagnostics {
    /// 在指定会话运行目录下创建诊断收集器（含 `worker-stderr.log`）。
    pub fn new(run_dir: PathBuf) -> std::io::Result<Self> {
        fs::create_dir_all(&run_dir)?;
        let diag_dir = run_dir.join("diagnostics");
        fs::create_dir_all(&diag_dir)?;
        let stderr_log = run_dir.join("worker-stderr.log");
        if !stderr_log.is_file() {
            fs::write(&stderr_log, "")?;
        }
        Ok(Self {
            run_dir,
            stderr_log,
            counter: AtomicU64::new(0),
        })
    }

    /// worker stderr 一行持续排空追加（浏览器 / Vite / 引擎诊断，不进协议流）。
    pub fn append_stderr(&self, line: &str) -> std::io::Result<()> {
        let mut file = OpenOptions::new().append(true).open(&self.stderr_log)?;
        writeln!(file, "{}", line.trim_end())
    }

    /// 写一条结构化故障诊断记录，返回文件路径。
    pub fn write_fault(
        &self,
        code: &str,
        message: &str,
        detail: serde_json::Value,
    ) -> std::io::Result<PathBuf> {
        let n = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let safe_code: String = code
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let path = self
            .run_dir
            .join("diagnostics")
            .join(format!("{safe_code}-{n:04}.json"));
        let record = json!({
            "at": now_rfc3339(),
            "code": code,
            "message": message,
            "detail": detail,
        });
        fs::write(&path, serde_json::to_string_pretty(&record)?)?;
        Ok(path)
    }

    /// 会话运行目录。
    pub fn run_dir(&self) -> &PathBuf {
        &self.run_dir
    }

    /// worker stderr 日志路径。
    pub fn stderr_log(&self) -> &PathBuf {
        &self.stderr_log
    }
}
