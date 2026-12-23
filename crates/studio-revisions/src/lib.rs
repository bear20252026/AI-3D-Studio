//! M3 候选版本与单一写入端。
//!
//! 所有修改通过 `RevisionManager` 的短临界区完成：先取得 `.revisions.lock` 文件锁
//! （同一时刻仅一个写入者），读取 `revisions.json`，应用一次操作，再以临时文件 +
//! rename 原子替换。提交只从当前 revision 向前生成新 revision；候选提交失败不会
//! 破坏当前 revision，候选本身保留（状态 `rejected`）并附带可追溯冲突详情。
//!
//! 冲突检查维度：
//! 1. 对象 ID + 基准版本：候选创建时记录 base revision；提交时若当前 revision 中同一
//!    对象的内容哈希与候选基准快照不同 → `stale_object_write`；
//! 2. 共享骨骼依赖：对象的 `bone_deps` 所引用骨骼在候选基准与当前 revision 之间发生
//!    变化（被其他候选提交修改）→ `shared_bone_dependency_conflict`，详情带对象 ID、
//!    骨骼 ID、基准 / 当前哈希与当前 revision；
//! 3. 骨骼写入本身过期 → `stale_bone_write`；
//! 4. 候选内写入时提供的 `base_object_hash` 与候选当前可写视图不一致 → 立即拒绝
//!    （过期写入），候选保持上一个本地状态可继续回退 / 重试。

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const REVISIONS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone)]
pub struct RevisionError {
    pub code: String,
    pub message: String,
    pub details: Value,
}

impl RevisionError {
    pub fn new(code: &str, message: impl Into<String>, details: Value) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            details,
        }
    }
    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new("invalid_argument", message, json!({}))
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new("not_found", message, json!({}))
    }
    pub fn busy(message: impl Into<String>) -> Self {
        Self::new("single_writer_busy", message, json!({}))
    }
    pub fn conflict(message: impl Into<String>, conflicts: &[Conflict]) -> Self {
        Self::new(
            "revision_conflict",
            message,
            json!({ "conflicts": conflicts }),
        )
    }
}

impl std::fmt::Display for RevisionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for RevisionError {}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// 内容哈希：对 JSON 规范化（serde_json 紧凑序列化 + 键排序由 BTreeMap / Value Map 保持）求 SHA-256。
pub fn content_hash(payload: &Value) -> String {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoredObject {
    pub object_id: String,
    pub payload: Value,
    pub content_hash: String,
    #[serde(default)]
    pub bone_deps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StoredBone {
    pub bone_id: String,
    pub payload: Value,
    pub content_hash: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RevisionState {
    #[serde(default)]
    pub objects: BTreeMap<String, StoredObject>,
    #[serde(default)]
    pub bones: BTreeMap<String, StoredBone>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Revision {
    pub id: String,
    pub parent: Option<String>,
    pub author: String,
    pub created_at_ms: u64,
    #[serde(default)]
    pub source_candidate: Option<String>,
    #[serde(default)]
    pub rolled_back_to: Option<String>,
    pub state: RevisionState,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObjectEdit {
    pub object_id: String,
    pub payload: Value,
    pub content_hash: String,
    #[serde(default)]
    pub bone_deps: Vec<String>,
    /// 提交时使用的基准对象哈希（写入时乐观并发检查）。
    #[serde(default)]
    pub base_object_hash: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BoneEdit {
    pub bone_id: String,
    pub payload: Value,
    pub content_hash: String,
    #[serde(default)]
    pub base_bone_hash: Option<String>,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Conflict {
    pub code: String,
    pub object_id: Option<String>,
    pub bone_id: Option<String>,
    pub base_revision: String,
    pub current_revision: String,
    pub base_hash: Option<String>,
    pub current_hash: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CommitAttempt {
    pub at_ms: u64,
    pub base_revision: String,
    pub current_revision: String,
    pub ok: bool,
    pub revision: Option<String>,
    pub conflicts: Vec<Conflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum CandidateStatus {
    Active,
    Committed,
    Rejected,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub base_revision: String,
    pub author: String,
    pub status: CandidateStatus,
    pub created_at_ms: u64,
    #[serde(default)]
    pub edits: BTreeMap<String, ObjectEdit>,
    #[serde(default)]
    pub bone_edits: BTreeMap<String, BoneEdit>,
    #[serde(default)]
    pub conflicts: Vec<Conflict>,
    #[serde(default)]
    pub attempts: Vec<CommitAttempt>,
    #[serde(default)]
    pub committed_revision: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RevisionStore {
    pub schema_version: u32,
    pub current_revision: String,
    pub next_rev_seq: u64,
    pub revisions: BTreeMap<String, Revision>,
    pub candidates: BTreeMap<String, Candidate>,
    pub write_log: Vec<WriteRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WriteRecord {
    pub at_ms: u64,
    pub actor: String,
    pub action: String,
    pub detail: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommitResult {
    pub candidate: Candidate,
    pub revision: Revision,
    pub merged: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CandidateCommitResult {
    pub candidate_id: String,
    pub committed: bool,
    pub revision: Option<String>,
    pub conflicts: Vec<Conflict>,
    #[serde(default)]
    pub merged_objects: Vec<String>,
    #[serde(default)]
    pub merged_bones: Vec<String>,
}

impl RevisionStore {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let now = now_unix_ms();
        let mut revisions = BTreeMap::new();
        revisions.insert(
            "main".to_string(),
            Revision {
                id: "main".to_string(),
                parent: None,
                author: "system".to_string(),
                created_at_ms: now,
                source_candidate: None,
                rolled_back_to: None,
                state: RevisionState::default(),
            },
        );
        Self {
            schema_version: REVISIONS_SCHEMA_VERSION,
            current_revision: "main".to_string(),
            next_rev_seq: 1,
            revisions,
            candidates: BTreeMap::new(),
            write_log: vec![WriteRecord {
                at_ms: now,
                actor: "system".into(),
                action: "init".into(),
                detail: json!({"revision":"main"}),
            }],
        }
    }

    pub fn current(&self) -> Result<&Revision, RevisionError> {
        self.revisions.get(&self.current_revision).ok_or_else(|| {
            RevisionError::new(
                "store_corrupt",
                "current_revision 不存在于 revisions",
                json!({}),
            )
        })
    }

    fn candidate(&self, id: &str) -> Result<&Candidate, RevisionError> {
        self.candidates
            .get(id)
            .ok_or_else(|| RevisionError::not_found(format!("候选不存在: {id}")))
    }

    fn candidate_mut(&mut self, id: &str) -> Result<&mut Candidate, RevisionError> {
        self.candidates
            .get_mut(id)
            .ok_or_else(|| RevisionError::not_found(format!("候选不存在: {id}")))
    }

    /// 候选可见的对象：若本地已有编辑则用编辑内容，否则读取 fork 基准 revision。
    fn candidate_view_object(&self, cand: &Candidate, object_id: &str) -> Option<String> {
        if let Some(edit) = cand.edits.get(object_id) {
            return Some(edit.content_hash.clone());
        }
        self.revisions
            .get(&cand.base_revision)
            .and_then(|r| r.state.objects.get(object_id))
            .map(|o| o.content_hash.clone())
    }

    fn candidate_view_bone(&self, cand: &Candidate, bone_id: &str) -> Option<String> {
        if let Some(edit) = cand.bone_edits.get(bone_id) {
            return Some(edit.content_hash.clone());
        }
        self.revisions
            .get(&cand.base_revision)
            .and_then(|r| r.state.bones.get(bone_id))
            .map(|b| b.content_hash.clone())
    }

    pub fn fork(
        &mut self,
        candidate_id: &str,
        base_revision: Option<&str>,
        author: &str,
    ) -> Result<Candidate, RevisionError> {
        if candidate_id.trim().is_empty() {
            return Err(RevisionError::invalid("candidate_id 不能为空"));
        }
        if self.candidates.contains_key(candidate_id) {
            return Err(RevisionError::new(
                "already_exists",
                format!("候选已存在: {candidate_id}"),
                json!({}),
            ));
        }
        let base = base_revision.unwrap_or(&self.current_revision).to_string();
        if !self.revisions.contains_key(&base) {
            return Err(RevisionError::not_found(format!(
                "基准 revision 不存在: {base}"
            )));
        }
        let cand = Candidate {
            id: candidate_id.to_string(),
            base_revision: base.clone(),
            author: author.to_string(),
            status: CandidateStatus::Active,
            created_at_ms: now_unix_ms(),
            edits: BTreeMap::new(),
            bone_edits: BTreeMap::new(),
            conflicts: vec![],
            attempts: vec![],
            committed_revision: None,
        };
        self.candidates
            .insert(candidate_id.to_string(), cand.clone());
        self.write_log.push(WriteRecord {
            at_ms: now_unix_ms(),
            actor: author.into(),
            action: "fork".into(),
            detail: json!({"candidate": candidate_id, "base_revision": base}),
        });
        Ok(cand)
    }

    /// 提交一个对象编辑到候选（不改变任何 revision）。`base_object_hash` 提供时必须等于候选视图中
    /// 该对象当前哈希，否则按过期写入拒绝且不修改候选。
    pub fn edit_object(
        &mut self,
        candidate_id: &str,
        object_id: &str,
        payload: Value,
        base_object_hash: Option<String>,
        bone_deps: Vec<String>,
    ) -> Result<Candidate, RevisionError> {
        if object_id.trim().is_empty() {
            return Err(RevisionError::invalid("object_id 不能为空"));
        }
        let cand = self.candidate(candidate_id)?.clone();
        if cand.status != CandidateStatus::Active {
            return Err(RevisionError::new(
                "candidate_not_active",
                format!("候选状态不是 active: {:?}", cand.status),
                json!({"candidate": candidate_id}),
            ));
        }
        let current_view = self.candidate_view_object(&cand, object_id);
        if let Some(expected) = &base_object_hash {
            if Some(expected) != current_view.as_ref() {
                let conflict = Conflict {
                    code: "stale_object_write".into(),
                    object_id: Some(object_id.to_string()),
                    bone_id: None,
                    base_revision: cand.base_revision.clone(),
                    current_revision: cand.base_revision.clone(),
                    base_hash: current_view.clone(),
                    current_hash: Some(expected.clone()),
                    message: "提供的 base_object_hash 与候选当前视图不一致，过期写入被拒绝".into(),
                };
                let c = self.candidate_mut(candidate_id)?;
                c.conflicts.push(conflict.clone());
                return Err(RevisionError::conflict(
                    "过期对象写入被拒绝；候选保留在上一个状态",
                    &[conflict],
                ));
            }
        }
        let mut deps = bone_deps;
        deps.sort();
        deps.dedup();
        // 引用骨骼必须存在于候选视图（基准或本地骨骼编辑）中。
        for dep in &deps {
            if self.candidate_view_bone(&cand, dep).is_none() {
                return Err(RevisionError::invalid(format!(
                    "骨骼不存在于候选视图: {dep}"
                )));
            }
        }
        let hash = content_hash(&payload);
        let c = self.candidate_mut(candidate_id)?;
        c.edits.insert(
            object_id.to_string(),
            ObjectEdit {
                object_id: object_id.to_string(),
                payload,
                content_hash: hash,
                bone_deps: deps,
                base_object_hash,
                updated_at_ms: now_unix_ms(),
            },
        );
        c.status = CandidateStatus::Active;
        c.conflicts.clear();
        Ok(c.clone())
    }

    pub fn edit_bone(
        &mut self,
        candidate_id: &str,
        bone_id: &str,
        payload: Value,
        base_bone_hash: Option<String>,
    ) -> Result<Candidate, RevisionError> {
        if bone_id.trim().is_empty() {
            return Err(RevisionError::invalid("bone_id 不能为空"));
        }
        let cand = self.candidate(candidate_id)?.clone();
        if cand.status != CandidateStatus::Active {
            return Err(RevisionError::new(
                "candidate_not_active",
                format!("候选状态不是 active: {:?}", cand.status),
                json!({}),
            ));
        }
        let current_view = self.candidate_view_bone(&cand, bone_id);
        if let Some(expected) = &base_bone_hash {
            if Some(expected) != current_view.as_ref() {
                let conflict = Conflict {
                    code: "stale_bone_write".into(),
                    object_id: None,
                    bone_id: Some(bone_id.to_string()),
                    base_revision: cand.base_revision.clone(),
                    current_revision: cand.base_revision.clone(),
                    base_hash: current_view.clone(),
                    current_hash: Some(expected.clone()),
                    message: "提供的 base_bone_hash 与候选当前视图不一致，过期骨骼写入被拒绝"
                        .into(),
                };
                let c = self.candidate_mut(candidate_id)?;
                c.conflicts.push(conflict.clone());
                return Err(RevisionError::conflict("过期骨骼写入被拒绝", &[conflict]));
            }
        }
        let hash = content_hash(&payload);
        let c = self.candidate_mut(candidate_id)?;
        c.bone_edits.insert(
            bone_id.to_string(),
            BoneEdit {
                bone_id: bone_id.to_string(),
                payload,
                content_hash: hash,
                base_bone_hash,
                updated_at_ms: now_unix_ms(),
            },
        );
        c.status = CandidateStatus::Active;
        c.conflicts.clear();
        Ok(c.clone())
    }

    /// 计算候选提交会遇到的冲突（不修改状态）。
    pub fn check_conflicts(&self, candidate_id: &str) -> Result<Vec<Conflict>, RevisionError> {
        let cand = self.candidate(candidate_id)?;
        let current = self.current()?;
        let base = self.revisions.get(&cand.base_revision).ok_or_else(|| {
            RevisionError::new("store_corrupt", "候选 base_revision 不存在", json!({}))
        })?;
        let mut conflicts = Vec::new();

        for (bone_id, edit) in &cand.bone_edits {
            let base_hash = base
                .state
                .bones
                .get(bone_id)
                .map(|b| b.content_hash.as_str());
            let cur_hash = current
                .state
                .bones
                .get(bone_id)
                .map(|b| b.content_hash.as_str());
            if base_hash != cur_hash {
                conflicts.push(Conflict {
                    code: "stale_bone_write".into(), object_id: None, bone_id: Some(bone_id.clone()),
                    base_revision: cand.base_revision.clone(), current_revision: current.id.clone(),
                    base_hash: base_hash.map(str::to_string), current_hash: cur_hash.map(str::to_string),
                    message: format!("骨骼 {bone_id} 在基准版本后被其他提交修改，过期骨骼写入被拒绝（候选哈希 {}）", edit.content_hash),
                });
            }
        }
        // 对象依赖的骨骼集合：已有编辑的 deps + 基准对象携带的 deps。
        for (object_id, edit) in &cand.edits {
            let base_obj_hash = base
                .state
                .objects
                .get(object_id)
                .map(|o| o.content_hash.as_str());
            let cur_obj_hash = current
                .state
                .objects
                .get(object_id)
                .map(|o| o.content_hash.as_str());
            if base_obj_hash != cur_obj_hash {
                conflicts.push(Conflict {
                    code: "stale_object_write".into(),
                    object_id: Some(object_id.clone()),
                    bone_id: None,
                    base_revision: cand.base_revision.clone(),
                    current_revision: current.id.clone(),
                    base_hash: base_obj_hash.map(str::to_string),
                    current_hash: cur_obj_hash.map(str::to_string),
                    message: format!(
                        "对象 {object_id} 在当前 revision 已变化（基准 {}，当前 {}）",
                        base_revision_or_none(&cand.base_revision),
                        current.id
                    ),
                });
            }
            let mut deps: Vec<String> = edit.bone_deps.clone();
            if let Some(obj) = base.state.objects.get(object_id) {
                deps.extend(obj.bone_deps.clone());
            }
            deps.sort();
            deps.dedup();
            for bone_id in deps {
                let base_bone_hash = base
                    .state
                    .bones
                    .get(&bone_id)
                    .map(|b| b.content_hash.clone());
                let cur_bone_hash = current
                    .state
                    .bones
                    .get(&bone_id)
                    .map(|b| b.content_hash.clone());
                if base_bone_hash != cur_bone_hash {
                    conflicts.push(Conflict {
                        code: "shared_bone_dependency_conflict".into(),
                        object_id: Some(object_id.clone()), bone_id: Some(bone_id.clone()),
                        base_revision: cand.base_revision.clone(), current_revision: current.id.clone(),
                        base_hash: base_bone_hash.clone(), current_hash: cur_bone_hash.clone(),
                        message: format!("对象 {object_id} 依赖共享骨骼 {bone_id}，但该骨骼在当前 revision 已被修改；请基于当前版本重新 fork 并重绑"),
                    });
                }
            }
        }
        Ok(conflicts)
    }

    /// 提交候选：无冲突则从当前 revision 生成新 revision，并标记候选 committed；
    /// 有冲突则拒绝（当前 revision 不变），候选标记 rejected 并保留冲突记录 / 历史尝试。
    pub fn commit(&mut self, candidate_id: &str) -> Result<CommitResult, RevisionError> {
        let cand = self.candidate(candidate_id)?.clone();
        if cand.status == CandidateStatus::Committed {
            return Err(RevisionError::new(
                "already_committed",
                "候选已提交",
                json!({"candidate": candidate_id}),
            ));
        }
        if cand.edits.is_empty() && cand.bone_edits.is_empty() {
            return Err(RevisionError::invalid("候选没有待提交的编辑"));
        }
        let conflicts = self.check_conflicts(candidate_id)?;
        let current_id = self.current_revision.clone();
        if !conflicts.is_empty() {
            let attempt = CommitAttempt {
                at_ms: now_unix_ms(),
                base_revision: cand.base_revision.clone(),
                current_revision: current_id,
                ok: false,
                revision: None,
                conflicts: conflicts.clone(),
            };
            let c = self.candidate_mut(candidate_id)?;
            c.status = CandidateStatus::Rejected;
            c.conflicts = conflicts.clone();
            c.attempts.push(attempt);
            return Err(RevisionError::conflict(
                "候选提交冲突；当前 revision 未改变，候选已保留以便回退 / 重新绑定",
                &conflicts,
            ));
        }
        let mut state = self.current()?.state.clone();
        let mut merged_bones = Vec::new();
        let mut merged_objects = Vec::new();
        for (bone_id, edit) in &cand.bone_edits {
            state.bones.insert(
                bone_id.clone(),
                StoredBone {
                    bone_id: bone_id.clone(),
                    payload: edit.payload.clone(),
                    content_hash: edit.content_hash.clone(),
                },
            );
            merged_bones.push(bone_id.clone());
        }
        for (object_id, edit) in &cand.edits {
            state.objects.insert(
                object_id.clone(),
                StoredObject {
                    object_id: object_id.clone(),
                    payload: edit.payload.clone(),
                    content_hash: edit.content_hash.clone(),
                    bone_deps: edit.bone_deps.clone(),
                },
            );
            merged_objects.push(object_id.clone());
        }
        let rev_id = format!("rev-{}", self.next_rev_seq);
        self.next_rev_seq += 1;
        let now = now_unix_ms();
        let revision = Revision {
            id: rev_id.clone(),
            parent: Some(current_id.clone()),
            author: cand.author.clone(),
            created_at_ms: now,
            source_candidate: Some(candidate_id.to_string()),
            rolled_back_to: None,
            state,
        };
        self.revisions.insert(rev_id.clone(), revision.clone());
        self.current_revision = rev_id.clone();
        let attempt = CommitAttempt {
            at_ms: now,
            base_revision: cand.base_revision.clone(),
            current_revision: current_id,
            ok: true,
            revision: Some(rev_id.clone()),
            conflicts: vec![],
        };
        let c = self.candidate_mut(candidate_id)?;
        c.status = CandidateStatus::Committed;
        c.conflicts.clear();
        c.committed_revision = Some(rev_id.clone());
        c.attempts.push(attempt);
        let merged: Vec<String> = merged_objects
            .iter()
            .chain(merged_bones.iter())
            .cloned()
            .collect();
        self.write_log.push(WriteRecord {
            at_ms: now,
            actor: cand.author.clone(),
            action: "commit".into(),
            detail: json!({"candidate": candidate_id, "revision": rev_id, "merged": merged}),
        });
        let candidate = self.candidate(candidate_id)?.clone();
        Ok(CommitResult {
            candidate,
            revision,
            merged,
        })
    }

    /// 回滚整个文档到历史 revision：生成一个新的 revision（不删除历史）。
    pub fn rollback_to(
        &mut self,
        revision_id: &str,
        author: &str,
    ) -> Result<Revision, RevisionError> {
        let target =
            self.revisions.get(revision_id).cloned().ok_or_else(|| {
                RevisionError::not_found(format!("revision 不存在: {revision_id}"))
            })?;
        let parent = self.current_revision.clone();
        let rev_id = format!("rev-{}", self.next_rev_seq);
        self.next_rev_seq += 1;
        let now = now_unix_ms();
        let revision = Revision {
            id: rev_id.clone(),
            parent: Some(parent.clone()),
            author: author.to_string(),
            created_at_ms: now,
            source_candidate: None,
            rolled_back_to: Some(revision_id.to_string()),
            state: target.state,
        };
        self.revisions.insert(rev_id.clone(), revision.clone());
        self.current_revision = rev_id.clone();
        self.write_log.push(WriteRecord {
            at_ms: now,
            actor: author.into(),
            action: "rollback".into(),
            detail: json!({"from": parent, "to_revision": revision_id, "new_revision": rev_id}),
        });
        Ok(revision)
    }

    /// 候选回退：清空本地编辑并回到 fork 基准（候选保留、状态恢复 active）。
    pub fn rollback_candidate(&mut self, candidate_id: &str) -> Result<Candidate, RevisionError> {
        let c = self.candidate_mut(candidate_id)?;
        c.edits.clear();
        c.bone_edits.clear();
        c.conflicts.clear();
        c.status = CandidateStatus::Active;
        c.committed_revision = None;
        Ok(c.clone())
    }
}

fn base_revision_or_none(s: &str) -> &str {
    s
}

/// 带单一写者文件锁的 revision 管理器。
#[derive(Debug, Clone)]
pub struct RevisionManager {
    pub path: PathBuf,
}

struct LockGuard {
    path: PathBuf,
}
impl Drop for LockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl RevisionManager {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
        }
    }

    fn lock_path(&self) -> PathBuf {
        let mut p = self.path.clone();
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "revisions.json".into());
        p.set_file_name(format!("{name}.lock"));
        p
    }

    fn acquire_lock(&self) -> Result<LockGuard, RevisionError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RevisionError::new("io", format!("创建目录失败: {e}"), json!({})))?;
        }
        let lp = self.lock_path();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&lp) {
                Ok(mut f) => {
                    let _ = write!(f, "pid={}\nat_ms={}", std::process::id(), now_unix_ms());
                    let _ = f.sync_all();
                    return Ok(LockGuard { path: lp });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // 陈旧锁回收：超过 60 秒视为崩溃残留（正常临界区为毫秒级）。
                    let stale = std::fs::metadata(&lp)
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.elapsed().ok())
                        .map(|d| d > Duration::from_secs(60))
                        .unwrap_or(false);
                    if stale {
                        let _ = std::fs::remove_file(&lp);
                        continue;
                    }
                    if Instant::now() >= deadline {
                        return Err(RevisionError::busy(
                            "revision store is busy: 另一写入者正在修改（单写端）",
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => {
                    return Err(RevisionError::new(
                        "io",
                        format!("获取写锁失败: {e}"),
                        json!({}),
                    ))
                }
            }
        }
    }

    fn load(&self) -> Result<RevisionStore, RevisionError> {
        if !self.path.exists() {
            return Ok(RevisionStore::new());
        }
        let bytes = std::fs::read(&self.path).map_err(|e| {
            RevisionError::new("io", format!("读取 revision 文件失败: {e}"), json!({}))
        })?;
        let store: RevisionStore = serde_json::from_slice(&bytes).map_err(|e| {
            RevisionError::new(
                "store_corrupt",
                format!("解析 revision 文件失败: {e}"),
                json!({}),
            )
        })?;
        if store.schema_version != REVISIONS_SCHEMA_VERSION {
            return Err(RevisionError::new(
                "store_corrupt",
                format!("不支持的 schema_version={}", store.schema_version),
                json!({}),
            ));
        }
        Ok(store)
    }

    fn save(&self, store: &RevisionStore) -> Result<(), RevisionError> {
        let tmp = self
            .path
            .with_extension(format!("tmp-{}-{}", std::process::id(), now_unix_ms()));
        let bytes = serde_json::to_vec(store)
            .map_err(|e| RevisionError::new("internal", format!("序列化失败: {e}"), json!({})))?;
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)
            .map_err(|e| RevisionError::new("io", format!("写临时文件失败: {e}"), json!({})))?;
        f.write_all(&bytes)
            .map_err(|e| RevisionError::new("io", format!("写临时文件失败: {e}"), json!({})))?;
        f.sync_all()
            .map_err(|e| RevisionError::new("io", format!("fsync 临时文件失败: {e}"), json!({})))?;
        drop(f);
        std::fs::rename(&tmp, &self.path).map_err(|e| {
            RevisionError::new("io", format!("原子替换 revision 文件失败: {e}"), json!({}))
        })?;
        #[cfg(unix)]
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let dir = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            if let Ok(df) = std::fs::File::open(dir) {
                let _ = df.sync_all();
            }
        }
        Ok(())
    }

    fn with_store<F, T>(&self, mutate: bool, f: F) -> Result<T, RevisionError>
    where
        F: FnOnce(&mut RevisionStore) -> Result<T, RevisionError>,
    {
        let _guard = if mutate {
            Some(self.acquire_lock()?)
        } else {
            None
        };
        let mut store = self.load()?;
        let result = f(&mut store);
        match (&result, mutate) {
            (Ok(_), true) => self.save(&store)?,
            // 冲突 / 过期写入也可能需要保存候选的冲突记录与 rejected 状态。
            (Err(_), true) => {
                let _ = self.save(&store);
            }
            _ => {}
        }
        result
    }

    pub fn ensure_init(&self, author: &str) -> Result<RevisionStore, RevisionError> {
        let mgr = self.clone();
        let _guard = mgr.acquire_lock()?;
        if self.path.exists() {
            return self.load();
        }
        let mut store = RevisionStore::new();
        if !author.is_empty() {
            store.write_log.push(WriteRecord {
                at_ms: now_unix_ms(),
                actor: author.into(),
                action: "init".into(),
                detail: json!({"revision":"main"}),
            });
        }
        self.save(&store)?;
        Ok(store)
    }

    pub fn load_store(&self) -> Result<RevisionStore, RevisionError> {
        self.load()
    }

    pub fn status(&self, revision_id: Option<&str>) -> Result<Revision, RevisionError> {
        let store = self.load()?;
        let id = revision_id.unwrap_or(&store.current_revision);
        store
            .revisions
            .get(id)
            .cloned()
            .ok_or_else(|| RevisionError::not_found(format!("revision 不存在: {id}")))
    }

    pub fn state_at(&self, revision_id: Option<&str>) -> Result<RevisionState, RevisionError> {
        Ok(self.status(revision_id)?.state)
    }

    pub fn fork(
        &self,
        candidate_id: &str,
        base_revision: Option<&str>,
        author: &str,
    ) -> Result<Candidate, RevisionError> {
        let cand = candidate_id.to_string();
        let base = base_revision.map(|s| s.to_string());
        let auth = author.to_string();
        self.with_store(true, move |s| s.fork(&cand, base.as_deref(), &auth))
    }

    pub fn edit_object(
        &self,
        candidate_id: &str,
        object_id: &str,
        payload: Value,
        base_object_hash: Option<String>,
        bone_deps: Vec<String>,
    ) -> Result<Candidate, RevisionError> {
        let c = candidate_id.to_string();
        let o = object_id.to_string();
        let a = auth_default();
        self.with_store(true, move |s| {
            let result = s.edit_object(&c, &o, payload, base_object_hash, bone_deps);
            if result.is_err() {
                s.write_log.push(WriteRecord {
                    at_ms: now_unix_ms(),
                    actor: a.clone(),
                    action: "stale_write_rejected".into(),
                    detail: json!({"candidate": c, "object_id": o}),
                });
            }
            result
        })
    }

    pub fn edit_bone(
        &self,
        candidate_id: &str,
        bone_id: &str,
        payload: Value,
        base_bone_hash: Option<String>,
    ) -> Result<Candidate, RevisionError> {
        let c = candidate_id.to_string();
        let b = bone_id.to_string();
        let a = auth_default();
        self.with_store(true, move |s| {
            let result = s.edit_bone(&c, &b, payload, base_bone_hash);
            if result.is_err() {
                s.write_log.push(WriteRecord {
                    at_ms: now_unix_ms(),
                    actor: a.clone(),
                    action: "stale_bone_rejected".into(),
                    detail: json!({"candidate": c, "bone_id": b}),
                });
            }
            result
        })
    }

    pub fn commit(&self, candidate_id: &str) -> Result<CommitResult, RevisionError> {
        let c = candidate_id.to_string();
        self.with_store(true, move |s| s.commit(&c))
    }

    pub fn rollback_to(&self, revision_id: &str, author: &str) -> Result<Revision, RevisionError> {
        let r = revision_id.to_string();
        let a = author.to_string();
        self.with_store(true, move |s| s.rollback_to(&r, &a))
    }

    pub fn rollback_candidate(&self, candidate_id: &str) -> Result<Candidate, RevisionError> {
        let c = candidate_id.to_string();
        self.with_store(true, move |s| s.rollback_candidate(&c))
    }
}

fn auth_default() -> String {
    "cli".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_mgr(tag: &str) -> (RevisionManager, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "studio-rev-{tag}-{}-{}",
            std::process::id(),
            now_unix_ms()
        ));
        let mgr = RevisionManager::new(dir.join("revisions.json"));
        mgr.ensure_init("test").unwrap();
        // 初始 main 写入 hand_r 骨骼与 base 对象，作为两个候选的 fork 基准。
        let mut store = mgr.load_store().unwrap();
        let s = &mut store;
        s.revisions.get_mut("main").unwrap().state.bones.insert(
            "bone:hand_r".into(),
            StoredBone {
                bone_id: "bone:hand_r".into(),
                payload: json!({"id":"bone:hand_r","position":[0.28,1.1,0.05]}),
                content_hash: content_hash(&json!({"id":"bone:hand_r","position":[0.28,1.1,0.05]})),
            },
        );
        s.revisions.get_mut("main").unwrap().state.objects.insert(
            "obj:body".into(),
            StoredObject {
                object_id: "obj:body".into(),
                payload: json!({"name":"body"}),
                content_hash: content_hash(&json!({"name":"body"})),
                bone_deps: vec!["bone:hand_r".into()],
            },
        );
        mgr.save(&store).unwrap();
        (mgr, dir)
    }

    #[test]
    fn independent_candidates_merge_and_conflict_is_traceable() {
        let (mgr, dir) = tmp_mgr("merge");
        let base_hash = mgr.state_at(None).unwrap().objects["obj:body"]
            .content_hash
            .clone();

        // 候选 A 与 B 从同一基准 fork：A 改 hand_r 骨骼，B 新增剑对象并绑定 hand_r。
        mgr.fork("cand-a", None, "alice").unwrap();
        let new_hand = json!({"id":"bone:hand_r","position":[0.35,1.12,0.05]});
        mgr.edit_bone("cand-a", "bone:hand_r", new_hand.clone(), None)
            .unwrap();
        let a = mgr.commit("cand-a").unwrap();
        assert_eq!(a.revision.id, "rev-1");

        mgr.fork("cand-b", Some("main"), "bob").unwrap();
        let sword = json!({"id":"obj:weapon:sword","vertices":[0,0,0,1,0,0,0,1,0]});
        mgr.edit_object(
            "cand-b",
            "obj:weapon:sword",
            sword.clone(),
            None,
            vec!["bone:hand_r".into()],
        )
        .unwrap();
        // 同骨骼依赖冲突：A 已改 hand_r，B 仍基于 main 的旧 hand_r 绑定 → 拒绝且候选保留。
        let err = mgr.commit("cand-b").unwrap_err();
        assert_eq!(err.code, "revision_conflict");
        assert!(err.details["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |c| c["code"] == "shared_bone_dependency_conflict" && c["bone_id"] == "bone:hand_r"
            ));
        let store = mgr.load_store().unwrap();
        let b = &store.candidates["cand-b"];
        assert_eq!(b.status, CandidateStatus::Rejected);
        assert!(!b.edits.is_empty(), "被拒绝候选必须保留可回退");
        assert_eq!(
            b.attempts.last().unwrap().conflicts[0].bone_id.as_deref(),
            Some("bone:hand_r")
        );
        assert_eq!(
            store.current_revision, "rev-1",
            "冲突提交不得推进 current revision"
        );

        // 候选 B 回退 / 重新基于当前版本 fork 后提交成功（两个独立候选合并）。
        let reset = mgr.rollback_candidate("cand-b").unwrap();
        assert!(reset.edits.is_empty());
        assert_eq!(reset.status, CandidateStatus::Active);
        mgr.fork("cand-b2", Some("rev-1"), "bob").unwrap();
        mgr.edit_object(
            "cand-b2",
            "obj:weapon:sword",
            sword.clone(),
            None,
            vec!["bone:hand_r".into()],
        )
        .unwrap();
        let merged = mgr.commit("cand-b2").unwrap();
        assert_eq!(merged.revision.id, "rev-2");
        assert!(merged.revision.state.bones.contains_key("bone:hand_r"));
        assert!(merged
            .revision
            .state
            .objects
            .contains_key("obj:weapon:sword"));

        // 历史独立候选（不同对象依赖不同 / 同一只读骨骼）可直接合并：C 与 D 从 rev-2 fork，编辑不同对象。
        mgr.fork("cand-c", None, "carol").unwrap();
        let obj_c = json!({"name":"shield"});
        mgr.edit_object(
            "cand-c",
            "obj:shield",
            obj_c.clone(),
            None,
            vec!["bone:hand_r".into()],
        )
        .unwrap();
        mgr.fork("cand-d", None, "dave").unwrap();
        let obj_d = json!({"name":"helmet"});
        mgr.edit_object("cand-d", "obj:helmet", obj_d.clone(), None, vec![])
            .unwrap();
        let c = mgr.commit("cand-c").unwrap();
        assert_eq!(c.revision.id, "rev-3");
        let d = mgr.commit("cand-d").unwrap();
        assert_eq!(d.revision.id, "rev-4");
        assert!(d.revision.state.objects.contains_key("obj:shield"));
        assert!(d.revision.state.objects.contains_key("obj:helmet"));

        // 过期写入：基于旧哈希编辑已被 D 提交的 obj:helmet 应被拒绝，候选保留。
        mgr.fork("cand-stale", Some("rev-3"), "eve").unwrap();
        let err = mgr
            .edit_object(
                "cand-stale",
                "obj:helmet",
                json!({"name":"helmet-v2"}),
                Some("deadbeef".into()),
                vec![],
            )
            .unwrap_err();
        assert_eq!(err.code, "revision_conflict");
        let store = mgr.load_store().unwrap();
        assert!(store.candidates["cand-stale"].edits.is_empty());
        assert!(store.candidates["cand-stale"]
            .conflicts
            .iter()
            .any(|c| c.code == "stale_object_write"));

        // 同一对象并发修改：另一个候选基于旧版本改 obj:shield 提交时 stale_object_write。
        mgr.fork("cand-conflict", Some("rev-2"), "frank").unwrap();
        mgr.edit_object(
            "cand-conflict",
            "obj:shield",
            json!({"name":"shield-v2"}),
            None,
            vec!["bone:hand_r".into()],
        )
        .unwrap();
        let err = mgr.commit("cand-conflict").unwrap_err();
        assert_eq!(err.code, "revision_conflict");
        assert!(err.details["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["code"] == "stale_object_write" && c["object_id"] == "obj:shield"));

        // 回滚到 rev-2：生成新 revision，历史不删除。
        let rb = mgr.rollback_to("rev-2", "carol").unwrap();
        assert_eq!(rb.id, "rev-5");
        assert_eq!(rb.rolled_back_to.as_deref(), Some("rev-2"));
        assert!(rb.state.objects.contains_key("obj:weapon:sword"));
        assert!(!rb.state.objects.contains_key("obj:shield"));
        assert!(mgr
            .status(Some("rev-4"))
            .unwrap()
            .state
            .objects
            .contains_key("obj:helmet"));
        let _ = base_hash;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_multi_writer_serializes_without_lost_updates() {
        use std::sync::{Arc, Barrier};
        let (mgr, dir) = tmp_mgr("concurrent");
        let mgr = Arc::new(mgr);
        let barrier = Arc::new(Barrier::new(4));
        let mut handles = Vec::new();
        for i in 0..4 {
            let m = mgr.clone();
            let b = barrier.clone();
            handles.push(std::thread::spawn(move || {
                b.wait();
                m.fork(&format!("cand-{i}"), None, "worker").unwrap();
                m.edit_object(
                    &format!("cand-{i}"),
                    &format!("obj:concurrent:{i}"),
                    json!({"i": i}),
                    None,
                    vec![],
                )
                .unwrap();
                m.commit(&format!("cand-{i}")).unwrap().revision.id
            }));
        }
        let ids: Vec<String> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let store = mgr.load_store().unwrap();
        for i in 0..4 {
            assert!(
                store
                    .revisions
                    .values()
                    .any(|r| r.state.objects.contains_key(&format!("obj:concurrent:{i}"))),
                "丢失对象 {i}"
            );
        }
        assert_eq!(
            store
                .write_log
                .iter()
                .filter(|w| w.action == "commit")
                .count(),
            4,
            "应产生 4 次提交"
        );
        let uniq: std::collections::BTreeSet<_> = ids.iter().collect();
        assert_eq!(uniq.len(), 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_store_stray_temp_and_stale_lock_recovery() {
        // 1) 截断/损坏的 store 必须明确报 store_corrupt，不静默当空库
        let dir = std::env::temp_dir().join(format!(
            "studio-rev-corrupt-{}-{}",
            std::process::id(),
            now_unix_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mgr = RevisionManager::new(dir.join("revisions.json"));
        std::fs::write(dir.join("revisions.json"), b"{\"schema_version\":1,").unwrap();
        let err = mgr.load_store().unwrap_err();
        assert_eq!(err.code, "store_corrupt");

        // 2) 遗留的损坏临时文件不影响后续原子保存/读取
        let (mgr2, dir2) = tmp_mgr("straytmp");
        std::fs::write(dir2.join("revisions.json.tmp-999999-1"), b"not-json").unwrap();
        mgr2.fork("cand-temp", None, "test").unwrap();
        mgr2.edit_object("cand-temp", "obj:temp", json!({"ok": true}), None, vec![])
            .unwrap();
        let c = mgr2.commit("cand-temp").unwrap();
        assert_eq!(c.revision.id, "rev-1");
        assert!(mgr2
            .status(Some("rev-1"))
            .unwrap()
            .state
            .objects
            .contains_key("obj:temp"));

        // 3) 超过 60 秒的旧锁应被回收并继续写入
        let lp = mgr2.lock_path();
        let lf = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&lp)
            .unwrap();
        lf.set_modified(SystemTime::now() - Duration::from_secs(120))
            .unwrap();
        drop(lf);
        mgr2.fork("cand-after-stale-lock", None, "test").unwrap();
        assert!(!lp.exists(), "临界区结束应清理锁文件");
        assert!(mgr2
            .load_store()
            .unwrap()
            .candidates
            .contains_key("cand-after-stale-lock"));
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }
}
