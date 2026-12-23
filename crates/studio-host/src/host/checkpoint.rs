//! M2 会话检查点：状态 / 工程摘要 / 台账结果原子落盘，并在 host 重启后恢复。
//!
//! 检查点位于 `<run_root>/<session>/checkpoint.json`。恢复时：
//! - 已完成 / 失败的任务与幂等响应重新灌入台账，`result` 仍可按原 `task_id` / `request_id` 查询；
//! - 旧代次快照可供 `status` 读取（标记 stale / recovered_from_checkpoint）；
//! - 下一次 `open` 使用检查点里的 generation + 1，旧结果 / 旧帧不会混入新代次。

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use studio_protocol::{LoadPhase, ProjectDigest, SessionSnapshot};

use super::ledger::CheckpointEntry;
use super::time::now_rfc3339;

/// 单会话检查点。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCheckpoint {
    pub version: u32,
    pub session_id: String,
    pub generation: u32,
    pub project: Option<ProjectDigest>,
    pub phase: LoadPhase,
    pub snapshot: Option<SessionSnapshot>,
    pub open_task_id: Option<String>,
    pub stopped: bool,
    pub latest_frame_at: Option<String>,
    pub latest_png_path: Option<String>,
    pub updated_at: String,
    #[serde(default)]
    pub requests: Vec<CheckpointEntry>,
}

impl SessionCheckpoint {
    pub fn path_for(run_root: &Path, session_id: &str) -> PathBuf {
        run_root.join(session_id).join("checkpoint.json")
    }

    /// 扫描运行根目录加载全部有效检查点；损坏文件跳过。
    pub fn load_all(run_root: &Path) -> Vec<SessionCheckpoint> {
        let mut out = Vec::new();
        let Ok(read) = std::fs::read_dir(run_root) else {
            return out;
        };
        for entry in read.flatten() {
            let path = entry.path().join("checkpoint.json");
            if let Ok(bytes) = std::fs::read(&path) {
                if let Ok(cp) = serde_json::from_slice::<SessionCheckpoint>(&bytes) {
                    if cp.version == 1 && !cp.session_id.is_empty() {
                        out.push(cp);
                    }
                }
            }
        }
        out
    }

    pub fn load(path: &Path) -> Option<SessionCheckpoint> {
        let bytes = std::fs::read(path).ok()?;
        let cp: SessionCheckpoint = serde_json::from_slice(&bytes).ok()?;
        (cp.version == 1).then_some(cp)
    }

    pub fn fresh(session_id: &str, generation: u32) -> Self {
        Self {
            version: 1,
            session_id: session_id.to_string(),
            generation,
            project: None,
            phase: LoadPhase::Queued,
            snapshot: None,
            open_task_id: None,
            stopped: false,
            latest_frame_at: None,
            latest_png_path: None,
            updated_at: now_rfc3339(),
            requests: Vec::new(),
        }
    }
}
