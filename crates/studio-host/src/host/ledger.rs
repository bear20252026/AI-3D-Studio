//! 请求 / 任务台账：幂等回放、冲突判定与离线结果留存。
//!
//! 规则对齐协议 §12：
//! - 同一 `request_id` + 相同方法 / 会话 / 参数（指纹一致）→ 回放已存响应，
//!   不重复执行副作用；
//! - 同一 `request_id` 但内容不同 → `request_conflict`；
//! - 任务结果按 `task_id` 或原 `request_id` 留存，客户端断线后仍可查询。

use std::collections::HashMap;

use studio_protocol::{
    classify, fingerprint, ErrorBody, ErrorCode, ReplayDecision, RequestEnvelope,
    ResponseEnvelope, TaskRecord, TaskStatus,
};

use super::time::now_rfc3339;

/// 一条请求的台账记录。
#[derive(Debug, Clone)]
pub struct LedgerEntry {
    /// 原始请求信封。
    pub envelope: RequestEnvelope,
    /// 请求指纹（规范化后 SHA-256 十六进制）。
    pub fingerprint: String,
    /// 关联任务号（open / motion / capture 等有任务的方法）。
    pub task_id: Option<String>,
    /// 留存的任务记录。
    pub record: TaskRecord,
    /// 已记录的响应信封（回放时原样返回）。
    pub response: Option<ResponseEnvelope>,
}

/// 台账：按请求 ID 与任务号双索引。
#[derive(Debug, Default)]
pub struct Ledger {
    by_request: HashMap<String, LedgerEntry>,
    by_task: HashMap<String, String>,
}

/// 受理结果：是回放已有记录，还是新受理。
#[derive(Debug, Clone)]
pub enum Admission {
    /// 同 ID 同内容：回放已有台账（不重复执行副作用）。
    Replay(Box<LedgerEntry>),
    /// 同 ID 不同内容：冲突，调用方返回 `request_conflict`。
    Conflict,
    /// 新请求：已建台账条目，等待执行回填。
    New(Box<LedgerEntry>),
}

impl Ledger {
    /// 登记一个新请求并返回受理判定。
    ///
    /// 若 `request_id` 已存在：指纹一致则回放；不一致则冲突。
    pub fn admit(&mut self, envelope: RequestEnvelope) -> Admission {
        let fp = fingerprint(&envelope);
        match self.by_request.get(envelope.request_id.as_str()) {
            Some(existing) => match classify(&existing.envelope, &envelope) {
                ReplayDecision::Replay => Admission::Replay(Box::new(existing.clone())),
                ReplayDecision::Conflict => Admission::Conflict,
                ReplayDecision::New => Admission::New(self.insert(envelope, fp)),
            },
            None => Admission::New(self.insert(envelope, fp)),
        }
    }

    fn insert(&mut self, envelope: RequestEnvelope, fp: String) -> Box<LedgerEntry> {
        let entry = LedgerEntry {
            envelope,
            fingerprint: fp,
            task_id: None,
            record: TaskRecord {
                task_id: String::new(),
                status: TaskStatus::Queued,
                submitted_at: now_rfc3339(),
                completed_at: None,
                result: None,
                error: None,
            },
            response: None,
        };
        self.by_request
            .insert(entry.envelope.request_id.as_str().to_string(), entry.clone());
        Box::new(entry)
    }

    /// 给台账条目关联任务号。
    pub fn attach_task(&mut self, request_id: &str, task_id: String) {
        if let Some(entry) = self.by_request.get_mut(request_id) {
            entry.task_id = Some(task_id.clone());
            entry.record.task_id = task_id.clone();
            self.by_task.insert(task_id, request_id.to_string());
        }
    }

    /// 按任务号取记录。
    pub fn task_record(&self, task_id: &str) -> Option<&TaskRecord> {
        self.by_task
            .get(task_id)
            .and_then(|req| self.by_request.get(req))
            .map(|e| &e.record)
    }

    /// 按原请求 ID 取记录。
    pub fn request_record(&self, request_id: &str) -> Option<&TaskRecord> {
        self.by_request.get(request_id).map(|e| &e.record)
    }

    /// 取台账条目（可变）。
    pub fn entry_mut(&mut self, request_id: &str) -> Option<&mut LedgerEntry> {
        self.by_request.get_mut(request_id)
    }

    /// 记录响应信封（回放时原样返回）。
    pub fn store_response(&mut self, request_id: &str, response: ResponseEnvelope) {
        if let Some(entry) = self.by_request.get_mut(request_id) {
            entry.response = Some(response);
        }
    }

    /// 取已记录的响应信封。
    pub fn recorded_response(&self, request_id: &str) -> Option<ResponseEnvelope> {
        self.by_request.get(request_id).and_then(|e| e.response.clone())
    }

    /// 标记任务成功并回填结果。
    pub fn complete_success(&mut self, task_id: &str, result: serde_json::Value) {
        let Some(req) = self.by_task.get(task_id).cloned() else {
            return;
        };
        if let Some(entry) = self.by_request.get_mut(&req) {
            entry.record.status = TaskStatus::Succeeded;
            entry.record.completed_at = Some(now_rfc3339());
            entry.record.result = Some(result);
            entry.record.error = None;
        }
    }

    /// 标记任务失败并回填错误体。
    pub fn complete_failure(&mut self, task_id: &str, error: ErrorBody) {
        let Some(req) = self.by_task.get(task_id).cloned() else {
            return;
        };
        if let Some(entry) = self.by_request.get_mut(&req) {
            entry.record.status = TaskStatus::Failed;
            entry.record.completed_at = Some(now_rfc3339());
            entry.record.error = Some(error);
        }
    }

    /// 把某任务标记为失败（按请求 ID）。
    pub fn fail_by_request(&mut self, request_id: &str, code: ErrorCode, message: &str, diagnostic_path: Option<&str>) {
        let entry = match self.by_request.get_mut(request_id) {
            Some(e) => e,
            None => return,
        };
        let mut details = studio_protocol::ErrorDetails {
            diagnostic_path: diagnostic_path.map(|s| s.to_string()),
            ..Default::default()
        };
        details.session_id = entry.envelope.session_id.as_ref().map(|s| s.as_str().to_string());
        entry.record.status = TaskStatus::Failed;
        entry.record.completed_at = Some(now_rfc3339());
        entry.record.error = Some(ErrorBody::new(code, message.to_string()).with_details(details));
    }

    /// 会话数（台账中尚在执行的任务归属，供 hello / 发现文件参考）。
    pub fn active_count(&self) -> usize {
        self.by_request
            .values()
            .filter(|e| {
                e.task_id.is_some()
                    && matches!(
                        e.record.status,
                        TaskStatus::Queued | TaskStatus::Running
                    )
            })
            .count()
    }

    /// 尚在执行的任务数；排除当前请求自身（当前条目已在台账中）。
    pub fn active_count_excluding(&self, request_id: &str) -> usize {
        self.by_request
            .values()
            .filter(|e| {
                e.envelope.request_id.as_str() != request_id
                    && e.task_id.is_some()
                    && matches!(
                        e.record.status,
                        TaskStatus::Queued | TaskStatus::Running
                    )
            })
            .count()
    }
}
