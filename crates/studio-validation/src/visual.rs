//! 视觉评审接口。
//!
//! 视觉评审与几何检测状态**分开记录**：几何检测由本 crate 本地确定性执行；
//! 视觉评审通过 [`VisualReviewer`] 接入外部视觉服务。未配置服务时返回
//! `status = "not_executed"` 并给出 `reason`，不会伪造问题或通过结论。

use serde::{Deserialize, Serialize};

use crate::camera::RenderOutput;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualReviewRequest {
    pub action: String,
    pub frame_index: Option<u32>,
    pub views: Vec<RenderOutput>,
    pub worst_frame_png: Option<String>,
    pub object_ids: Vec<String>,
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualIssue {
    pub id: String,
    /// 问题所属对象 ID（视觉模型只能从请求给出的候选对象中挑选）。
    pub object_id: Option<String>,
    /// 机位 / 视角名（front/back/side/worst_frame）。
    pub view: String,
    pub frame_index: Option<u32>,
    /// 问题位置的文字描述（例如“腰部右侧衣摆”）。
    pub location: String,
    /// 归一化图像区域 [min_x, min_y, max_x, max_y]，坐标 0..1。
    pub region: [f32; 4],
    pub severity: String,
    pub description: String,
    /// 修改建议。
    pub suggestion: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VisualReviewStatus {
    Executed,
    NotExecuted,
}

impl VisualReviewStatus {
    pub fn as_str(&self) -> &'static str {
        match self { VisualReviewStatus::Executed => "executed", VisualReviewStatus::NotExecuted => "not_executed" }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisualReviewReport {
    pub status: VisualReviewStatus,
    pub executed: bool,
    pub provider: String,
    pub reason: Option<String>,
    pub reviewed_images: usize,
    pub issues: Vec<VisualIssue>,
}

pub trait VisualReviewer {
    fn provider(&self) -> String;
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport;
}

/// 默认：未配置视觉服务。明确记录 `status=not_executed` 与原因。
#[derive(Debug, Clone)]
pub struct UnconfiguredVisualReviewer {
    pub provider: String,
    pub reason: String,
}

impl UnconfiguredVisualReviewer {
    pub fn new(reason: impl Into<String>) -> Self {
        Self { provider: "unconfigured".into(), reason: reason.into() }
    }
    /// 从环境变量构造：`STUDIO_VISUAL_REVIEW_ENDPOINT` 未设置 / 离线构建均不执行。
    pub fn from_env() -> Self {
        match std::env::var("STUDIO_VISUAL_REVIEW_ENDPOINT") {
            Err(_) => Self::new("未配置视觉评审服务：环境变量 STUDIO_VISUAL_REVIEW_ENDPOINT 未设置；视觉评审未执行，仅记录几何检测结果"),
            Ok(ep) if ep.trim().is_empty() => Self::new("未配置视觉评审服务：STUDIO_VISUAL_REVIEW_ENDPOINT 为空；视觉评审未执行"),
            Ok(ep) => Self::new(format!("视觉评审服务端点 {ep} 已配置，但当前离线构建未接入该外部服务调用；视觉评审未执行，仅记录几何检测结果")),
        }
    }
}

impl VisualReviewer for UnconfiguredVisualReviewer {
    fn provider(&self) -> String { self.provider.clone() }
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport {
        VisualReviewReport {
            status: VisualReviewStatus::NotExecuted,
            executed: false,
            provider: self.provider.clone(),
            reason: Some(self.reason.clone()),
            reviewed_images: request.views.len() + usize::from(request.worst_frame_png.is_some()),
            issues: Vec::new(),
        }
    }
}

/// 静态/模拟视觉评审器（用于测试协议与合并逻辑；也可作为离线人工/脚本输入载体）。
#[derive(Debug, Clone)]
pub struct StaticVisualReviewer {
    pub provider: String,
    pub issues: Vec<VisualIssue>,
}

impl StaticVisualReviewer {
    pub fn new(issues: Vec<VisualIssue>) -> Self {
        Self { provider: "static".into(), issues }
    }
}

impl VisualReviewer for StaticVisualReviewer {
    fn provider(&self) -> String { self.provider.clone() }
    fn review(&self, request: &VisualReviewRequest) -> VisualReviewReport {
        // 只保留属于请求中候选对象的对象 ID，避免模型幻觉出不存在的对象。
        let known: std::collections::BTreeSet<&str> = request.object_ids.iter().map(|s| s.as_str()).collect();
        let issues = self.issues.iter().filter(|i| i.object_id.as_deref().map_or(true, |id| known.contains(id))).cloned().collect::<Vec<_>>();
        let status = if request.views.is_empty() && request.worst_frame_png.is_none() {
            VisualReviewStatus::NotExecuted
        } else {
            VisualReviewStatus::Executed
        };
        VisualReviewReport {
            status,
            executed: status == VisualReviewStatus::Executed,
            provider: self.provider.clone(),
            reason: (status == VisualReviewStatus::NotExecuted).then(|| "没有可评审的渲染图".to_string()),
            reviewed_images: request.views.len() + usize::from(request.worst_frame_png.is_some()),
            issues,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> VisualReviewRequest {
        VisualReviewRequest { action: "walk".into(), frame_index: Some(2), views: vec![RenderOutput { view: "front".into(), path: "/tmp/front.png".into(), width: 16, height: 16, sha256: "x".into(), triangles_total: 1, triangles_drawn: 1, pixels_covered: 1 }], worst_frame_png: None, object_ids: vec!["obj:cloak".into()], prompt: None }
    }

    #[test]
    fn unconfigured_records_not_executed_with_reason() {
        let r = UnconfiguredVisualReviewer::new("no service").review(&req());
        assert_eq!(r.status, VisualReviewStatus::NotExecuted);
        assert!(!r.executed);
        assert_eq!(r.reason.as_deref(), Some("no service"));
        assert!(r.issues.is_empty());
        let j = serde_json::to_value(&r).unwrap();
        assert_eq!(j["status"], "not_executed");
    }

    #[test]
    fn static_reviewer_filters_unknown_objects_and_reports_issue_location() {
        let v = StaticVisualReviewer::new(vec![
            VisualIssue { id: "v1".into(), object_id: Some("obj:cloak".into()), view: "front".into(), frame_index: Some(2), location: "腰部右侧衣摆".into(), region: [0.4, 0.5, 0.6, 0.8], severity: "medium".into(), description: "穿透".into(), suggestion: "增大该处碰撞偏移 0.02".into() },
            VisualIssue { id: "v2".into(), object_id: Some("obj:ghost".into()), view: "front".into(), frame_index: None, location: "x".into(), region: [0.0, 0.0, 1.0, 1.0], severity: "low".into(), description: "d".into(), suggestion: "s".into() },
        ]);
        let r = v.review(&req());
        assert_eq!(r.status, VisualReviewStatus::Executed);
        assert_eq!(r.issues.len(), 1);
        assert_eq!(r.issues[0].object_id.as_deref(), Some("obj:cloak"));
        assert!(r.issues[0].suggestion.contains("偏移"));
    }
}
