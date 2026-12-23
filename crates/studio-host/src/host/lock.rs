//! 启动锁：独占创建、陈旧锁回收与双开检测。
//!
//! 锁文件 `<runtime>/<instance>.lock`，内容为 JSON `{pid, started_at}`。
//!
//! 语义：
//! - 启动时独占创建锁文件；已存在则读取其中 PID，检查进程是否存活。
//! - 存活：第二个 `studiod` **不得接管**，打印诊断后以非 0 退出（只做身份 /
//!   路径同名检测，不接管端口或路径相同但身份 / 协议版本不符的旧服务）。
//! - 陈旧（PID 已不存在）：删除后重新独占创建，完成回收。
//! - 退出时仅删除自己拥有的锁 / 发现文件 / socket。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::time::now_rfc3339;

/// 启动锁获取错误。
#[derive(Debug, Error)]
pub enum LockError {
    /// 已有存活服务持有该实例锁（双开）；本进程不得接管。
    #[error("实例 {instance} 已由 PID {pid} 持有（存活服务在运行），不得接管")]
    AlreadyRunning { instance: String, pid: u32 },
    /// 文件系统 / 序列化错误。
    #[error("启动锁 IO 错误: {0}")]
    Io(#[from] std::io::Error),
}

/// 锁文件内容。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LockContent {
    pub pid: u32,
    pub started_at: String,
}

/// PID 是否仍存活。
#[cfg(unix)]
fn pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let r = unsafe { libc::kill(pid as i32, 0) };
    if r == 0 {
        return true;
    }
    let err = std::io::Error::last_os_error();
    match err.raw_os_error() {
        Some(libc::ESRCH) => false,
        // EPERM 表示进程存在但属于其他用户：视为存活。
        _ => true,
    }
}

/// Windows 下 PID 存活检测。
///
/// 注意：本仓库未在 Windows 真机验证；此处仅按 OpenProcess 语义占位。
/// 真实 ACL / 进程句柄行为见 `host/README.md` 未测项。
#[cfg(windows)]
fn pid_alive(pid: u32) -> bool {
    let _ = pid;
    true
}

/// 持有的启动锁句柄。
#[derive(Debug)]
pub struct StartupLock {
    runtime_dir: PathBuf,
    instance: String,
    content: LockContent,
    owned: bool,
}

impl StartupLock {
    /// 确保运行目录存在且权限仅当前用户（`0700`）。
    pub fn ensure_runtime_dir(dir: &Path) -> Result<(), std::io::Error> {
        fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(())
    }

    /// 获取实例启动锁；陈旧锁自动回收。
    pub fn acquire(runtime_dir: &Path, instance: &str) -> Result<Self, LockError> {
        Self::ensure_runtime_dir(runtime_dir)?;
        let lock_path = runtime_dir.join(format!("{instance}.lock"));

        // 先尝试读取现有锁，判断存活 / 陈旧。
        if lock_path.is_file() {
            let existing = fs::read_to_string(&lock_path)
                .ok()
                .and_then(|text| serde_json::from_str::<LockContent>(text.trim()).ok());
            match existing {
                Some(content) if pid_alive(content.pid) => {
                    return Err(LockError::AlreadyRunning {
                        instance: instance.to_string(),
                        pid: content.pid,
                    });
                }
                Some(_stale) => {
                    // 陈旧锁：回收后重新创建。
                    let _ = fs::remove_file(&lock_path);
                }
                None => {
                    // 锁内容损坏：按陈旧处理，回收后重新创建。
                    let _ = fs::remove_file(&lock_path);
                }
            }
        }

        let content = LockContent {
            pid: std::process::id(),
            started_at: now_rfc3339(),
        };
        let text = serde_json::to_string_pretty(&content)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        // 独占创建：O_CREAT | O_EXCL。
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)?;
        let _ = file;
        fs::write(&lock_path, text)?;

        Ok(Self {
            runtime_dir: runtime_dir.to_path_buf(),
            instance: instance.to_string(),
            content,
            owned: true,
        })
    }

    /// 锁文件路径。
    pub fn lock_path(&self) -> PathBuf {
        self.runtime_dir.join(format!("{}.lock", self.instance))
    }

    /// 锁内容（PID / 启动时间）。
    pub fn content(&self) -> &LockContent {
        &self.content
    }

    /// 释放锁：仅删除自己拥有的锁文件。
    pub fn release(&mut self) {
        if !self.owned {
            return;
        }
        let _ = fs::remove_file(self.lock_path());
        self.owned = false;
    }
}

impl Drop for StartupLock {
    fn drop(&mut self) {
        self.release();
    }
}
