//! 反馈循环：每轮从最新候选重新抓图，按原动作 + 保留动作复测，几何/视觉分开判定，失败候选自动回退。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use studio_geometry::{Bone, GeometryDocument, GeometryObject, Material};
use studio_revisions::{CandidateStatus, RevisionManager, RevisionState};

use crate::camera::{
    align_camera, canonical_views, render_document_png, CameraAlignment, CameraSpec, RenderOutput,
};
use crate::diff::{collision_delta, diff_images, diff_mesh, CollisionDelta, ImageDiff, MeshDiff};
use crate::mesh::{evaluate_sequence, translate_object, FrameScene, SequenceCollisionReport};
use crate::visual::{
    visual_reviewer_from_env, VisualIssue, VisualReviewReport, VisualReviewRequest,
    VisualReviewStatus, VisualReviewer,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionSpec {
    pub name: String,
    pub frames: u32,
    /// 动作中被位移的对象 ID（可选；None 表示静态保留动作）。
    #[serde(default)]
    pub moving_object: Option<String>,
    /// 动作末帧相对首帧的总位移。
    #[serde(default)]
    pub total_offset: [f32; 3],
    /// 保留动作：候选修改后必须复测，且不得比基准更差。
    #[serde(default)]
    pub retained: bool,
}

#[derive(Debug, Clone)]
pub struct FeedbackConfig {
    pub output_dir: PathBuf,
    pub round: u32,
    pub cameras: Vec<CameraSpec>,
    pub art_reference_cameras: Vec<CameraSpec>,
    pub camera_tolerance: f32,
    /// 参与碰撞检测的对象对（如 body/cloak）。
    pub pairs: Vec<(String, String)>,
    /// 原动作 + 保留动作。
    pub actions: Vec<ActionSpec>,
    pub max_intersecting_triangles: usize,
    pub max_persistent_frames: usize,
    pub max_penetration_depth: f32,
    pub retained_must_not_regress: bool,
    pub require_visual_review: bool,
    pub visual_prompt: Option<String>,
}

impl FeedbackConfig {
    pub fn new(output_dir: impl Into<PathBuf>) -> Self {
        let views = canonical_views(256, 256);
        Self {
            output_dir: output_dir.into(),
            round: 1,
            art_reference_cameras: views.clone(),
            cameras: views,
            camera_tolerance: 0.01,
            pairs: Vec::new(),
            actions: Vec::new(),
            max_intersecting_triangles: 0,
            max_persistent_frames: 0,
            max_penetration_depth: 0.02,
            retained_must_not_regress: true,
            require_visual_review: false,
            visual_prompt: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ViewImageDiff {
    pub view: String,
    pub before: ImageDiff,
    pub after: ImageDiff,
}

impl ViewImageDiff {
    fn new(view: &str, d: ImageDiff) -> Self {
        Self {
            view: view.to_string(),
            before: d.clone(),
            after: d,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResult {
    pub action: String,
    pub retained: bool,
    pub frames: u32,
    pub baseline: SequenceCollisionReport,
    pub candidate: SequenceCollisionReport,
    pub delta: CollisionDelta,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeometryDetection {
    /// `executed` / `failed_to_run`（几何检测是本地确定性执行，始终有状态）。
    pub status: String,
    pub executed: bool,
    pub passed: bool,
    pub reasons: Vec<String>,
    pub evaluated_actions: usize,
    pub retained_actions: usize,
    pub camera_aligned: bool,
    pub candidate_max_intersecting_triangles: usize,
    pub candidate_max_persistent_frames: usize,
    pub candidate_max_penetration_depth: f32,
    pub candidate_max_affected_vertices: usize,
    pub candidate_worst_frame_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeedbackReport {
    pub schema_version: u32,
    pub round: u32,
    pub candidate_id: Option<String>,
    pub candidate_status_before: Option<String>,
    pub candidate_status_after: Option<String>,
    pub baseline_revision: String,
    pub candidate_revision: String,
    pub latest_revision_before: String,
    pub latest_revision_after: String,
    pub output_dir: String,
    pub baseline_geometry_path: String,
    pub candidate_geometry_path: String,
    pub camera_alignments: Vec<CameraAlignment>,
    pub renders_baseline: Vec<RenderOutput>,
    pub renders_candidate: Vec<RenderOutput>,
    pub image_diffs: Vec<ViewImageDiff>,
    pub mesh_diff: MeshDiff,
    pub action_results: Vec<ActionResult>,
    pub geometry_detection: GeometryDetection,
    pub visual_review: VisualReviewReport,
    pub visual_issues: Vec<VisualIssue>,
    pub visual_pass: Option<bool>,
    /// `accepted` 或 `rolled_back`。
    pub decision: String,
    pub accepted: bool,
    pub rolled_back: bool,
    pub rollback_revision: Option<String>,
    pub rollback_reverted_to: Option<String>,
    pub reasons: Vec<String>,
    pub image_diff_totals: ImageDiffTotals,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImageDiffTotals {
    pub views_compared: usize,
    pub changed_pixels: u64,
    pub total_pixels: u64,
    pub changed_ratio: f32,
    pub identical_views: usize,
}

fn synth_material(id: &str) -> Material {
    Material {
        id: id.to_string(),
        name: id.to_string(),
        base_color: [0.72, 0.74, 0.80, 1.0],
        metallic: 0.1,
        roughness: 0.7,
    }
}

/// 把 revision 状态（对象 / 骨骼的 JSON payload）重建为可校验的几何文档。
/// 材质未存入 revision 时按对象引用 ID 合成同色占位材质，保证文档校验通过且前后对照稳定。
pub fn document_from_state(state: &RevisionState) -> Result<GeometryDocument, String> {
    let mut doc = GeometryDocument::new();
    for stored in state.objects.values() {
        let obj: GeometryObject = serde_json::from_value(stored.payload.clone())
            .map_err(|e| format!("对象 {} payload 解析失败: {e}", stored.object_id))?;
        doc.objects.push(obj);
    }
    for stored in state.bones.values() {
        let bone: Bone = serde_json::from_value(stored.payload.clone())
            .map_err(|e| format!("骨骼 {} payload 解析失败: {e}", stored.bone_id))?;
        doc.bones.push(bone);
    }
    let mut mats: BTreeMap<String, Material> = BTreeMap::new();
    for o in &doc.objects {
        if let Some(m) = &o.material {
            mats.entry(m.clone()).or_insert_with(|| synth_material(m));
        }
    }
    doc.materials = mats.into_values().collect();
    doc.validate()?;
    Ok(doc)
}

fn candidate_view_state(
    mgr: &RevisionManager,
    store: &studio_revisions::RevisionStore,
    candidate_id: &str,
) -> Result<(String, RevisionState), String> {
    let cand = store
        .candidates
        .get(candidate_id)
        .ok_or_else(|| format!("候选不存在: {candidate_id}"))?;
    if cand.status == CandidateStatus::Committed {
        let rid = cand
            .committed_revision
            .clone()
            .unwrap_or_else(|| cand.base_revision.clone());
        let state = store
            .revisions
            .get(&rid)
            .map(|r| r.state.clone())
            .ok_or_else(|| format!("revision 不存在: {rid}"))?;
        return Ok((rid, state));
    }
    let base = store
        .revisions
        .get(&cand.base_revision)
        .map(|r| r.state.clone())
        .ok_or_else(|| format!("基准 revision 不存在: {}", cand.base_revision))?;
    let mut state = base;
    for (id, edit) in &cand.edits {
        state.objects.insert(
            id.clone(),
            studio_revisions::StoredObject {
                object_id: id.clone(),
                payload: edit.payload.clone(),
                content_hash: edit.content_hash.clone(),
                bone_deps: edit.bone_deps.clone(),
            },
        );
    }
    for (id, edit) in &cand.bone_edits {
        state.bones.insert(
            id.clone(),
            studio_revisions::StoredBone {
                bone_id: id.clone(),
                payload: edit.payload.clone(),
                content_hash: edit.content_hash.clone(),
            },
        );
    }
    let _ = mgr;
    Ok((format!("candidate:{candidate_id}"), state))
}

fn build_frames(doc: &GeometryDocument, action: &ActionSpec) -> Vec<FrameScene> {
    let n = action.frames.max(1);
    (0..n)
        .map(|fi| {
            let t = if n <= 1 {
                0.0
            } else {
                fi as f32 / (n - 1) as f32
            };
            let mut objects = doc.objects.clone();
            if let Some(mid) = &action.moving_object {
                if let Some(pos) = objects.iter().position(|o| &o.id == mid) {
                    let delta = [
                        action.total_offset[0] * t,
                        action.total_offset[1] * t,
                        action.total_offset[2] * t,
                    ];
                    objects[pos] = translate_object(&objects[pos], delta);
                }
            }
            FrameScene {
                action: action.name.clone(),
                frame_index: fi,
                objects,
            }
        })
        .collect()
}

fn run_actions(
    doc: &GeometryDocument,
    config: &FeedbackConfig,
    out_subdir: &Path,
    prefix: &str,
) -> Vec<ActionResult> {
    let dummy_base: Vec<ActionResult> = Vec::new();
    let _ = dummy_base;
    let mut results = Vec::new();
    for action in &config.actions {
        let frames = build_frames(doc, action);
        let dir = out_subdir.join(format!("worst_{prefix}_{}", action.name));
        let camera = config
            .cameras
            .first()
            .cloned()
            .unwrap_or_else(|| canonical_views(256, 256)[0].clone());
        let seq = evaluate_sequence(&frames, &config.pairs, Some(&dir), &camera);
        // 用空报告占位，调用方在外部填入基准后计算 delta；此处保存 candidate 结果。
        let empty = SequenceCollisionReport::default();
        results.push(ActionResult {
            action: action.name.clone(),
            retained: action.retained,
            frames: frames.len() as u32,
            delta: collision_delta(&empty, &seq),
            baseline: empty,
            candidate: seq,
        });
    }
    results
}

/// 执行一轮反馈评估。
///
/// 流程：加载最新 revision / 候选视图 → 落盘并校验几何 → 原画机位对齐 → 多视角无头渲染（基准 + 候选）
/// → PNG / 网格对比 → 原动作与保留动作碰撞复测 → 视觉评审（未配置则 `not_executed` + reason）
/// → 决定 accepted 或 rolled_back（失败时调用 `rollback_to(基准 revision)`，候选记录保留可回退）。
pub fn evaluate_feedback_round(
    mgr: &RevisionManager,
    candidate_id: Option<&str>,
    reviewer: Option<&dyn VisualReviewer>,
    config: &FeedbackConfig,
) -> Result<FeedbackReport, String> {
    std::fs::create_dir_all(&config.output_dir).map_err(|e| e.to_string())?;
    let store = mgr.load_store().map_err(|e| e.message)?;
    let latest_before = store.current_revision.clone();
    let (candidate_revision_label, baseline_rev, candidate_state, candidate_status_before) =
        match candidate_id {
            Some(cid) => {
                let cand = store
                    .candidates
                    .get(cid)
                    .ok_or_else(|| format!("候选不存在: {cid}"))?;
                let (label, state) = candidate_view_state(mgr, &store, cid)?;
                (
                    label,
                    cand.base_revision.clone(),
                    state,
                    Some(format!("{:?}", cand.status).to_lowercase()),
                )
            }
            None => {
                let rev = store
                    .revisions
                    .get(&store.current_revision)
                    .ok_or_else(|| "当前 revision 不存在".to_string())?;
                let parent = rev.parent.clone().unwrap_or_else(|| rev.id.clone());
                (rev.id.clone(), parent, rev.state.clone(), None)
            }
        };
    let baseline_state = store
        .revisions
        .get(&baseline_rev)
        .map(|r| r.state.clone())
        .ok_or_else(|| format!("基准 revision 不存在: {baseline_rev}"))?;
    let baseline_doc = document_from_state(&baseline_state)?;
    let candidate_doc =
        document_from_state(&candidate_state).map_err(|e| format!("候选几何校验失败: {e}"))?;

    let baseline_geom = config.output_dir.join("baseline.geom.json");
    let candidate_geom = config.output_dir.join("candidate.geom.json");
    baseline_doc.write_atomic(&baseline_geom)?;
    candidate_doc.write_atomic(&candidate_geom)?;

    // 机位对齐
    let mut camera_alignments = Vec::new();
    for cam in &config.cameras {
        let reference = config
            .art_reference_cameras
            .iter()
            .find(|r| r.name == cam.name)
            .cloned()
            .unwrap_or_else(|| cam.clone());
        let mut candidate_cam = cam.clone();
        let align = align_camera(&reference, &candidate_cam, config.camera_tolerance);
        candidate_cam.aligned_with_art = align.aligned;
        camera_alignments.push(align);
    }

    // 多视角无头渲染（每轮重新生成 PNG，不复用旧候选图）
    let base_dir = config.output_dir.join("baseline");
    let cand_dir = config.output_dir.join("candidate");
    let diff_dir = config.output_dir.join("diff");
    let mut renders_baseline = Vec::new();
    let mut renders_candidate = Vec::new();
    let mut image_diffs = Vec::new();
    let mut totals = ImageDiffTotals::default();
    for cam in &config.cameras {
        let bp = base_dir.join(format!("{}.png", cam.name));
        let cp = cand_dir.join(format!("{}.png", cam.name));
        let b = render_document_png(cam, &baseline_doc, &bp)?;
        let c = render_document_png(cam, &candidate_doc, &cp)?;
        let dp = diff_dir.join(format!("{}.png", cam.name));
        let d = diff_images(Path::new(&b.path), Path::new(&c.path), Some(&dp))?;
        totals.views_compared += 1;
        totals.changed_pixels += d.changed_pixels;
        totals.total_pixels += d.total_pixels;
        totals.changed_ratio = if totals.total_pixels == 0 {
            0.0
        } else {
            totals.changed_pixels as f32 / totals.total_pixels as f32
        };
        if d.identical {
            totals.identical_views += 1;
        }
        image_diffs.push(ViewImageDiff::new(&cam.name, d));
        renders_baseline.push(b);
        renders_candidate.push(c);
    }

    let mesh_diff = diff_mesh(&baseline_doc, &candidate_doc);

    // 原动作 + 保留动作复测
    let base_actions = run_actions(&baseline_doc, config, &config.output_dir, "baseline");
    let cand_actions = run_actions(&candidate_doc, config, &config.output_dir, "candidate");
    let mut action_results = Vec::new();
    for (b, c) in base_actions.into_iter().zip(cand_actions) {
        let delta = collision_delta(&b.candidate, &c.candidate);
        action_results.push(ActionResult {
            action: c.action,
            retained: c.retained,
            frames: c.frames,
            baseline: b.candidate,
            candidate: c.candidate,
            delta,
        });
    }

    // 几何判定
    let mut reasons = Vec::new();
    let mut geometry_reasons = Vec::new();
    let camera_aligned = camera_alignments.iter().all(|a| a.aligned);
    if !camera_aligned {
        geometry_reasons.push("相机机位未与原画参考对齐".to_string());
    }
    let mut max_tris = 0usize;
    let mut max_persist = 0usize;
    let mut max_depth = 0.0f32;
    let mut max_affected = 0usize;
    let mut worst_paths = Vec::new();
    let mut retained_actions = 0usize;
    for ar in &action_results {
        max_tris = max_tris.max(ar.candidate.intersecting_triangles_peak);
        max_persist = max_persist.max(ar.candidate.persistent_frames_max);
        max_depth = max_depth.max(ar.candidate.max_penetration_depth);
        max_affected = max_affected.max(ar.candidate.affected_vertices_peak);
        if let Some(p) = &ar.candidate.worst_frame_path {
            worst_paths.push(p.clone());
        }
        if ar.candidate.intersecting_triangles_peak > config.max_intersecting_triangles {
            geometry_reasons.push(format!(
                "动作 {} 相交三角形峰值 {} > 阈值 {}",
                ar.action,
                ar.candidate.intersecting_triangles_peak,
                config.max_intersecting_triangles
            ));
        }
        if ar.candidate.persistent_frames_max > config.max_persistent_frames {
            geometry_reasons.push(format!(
                "动作 {} 持续相交帧 {} > 阈值 {}",
                ar.action, ar.candidate.persistent_frames_max, config.max_persistent_frames
            ));
        }
        if ar.candidate.max_penetration_depth > config.max_penetration_depth {
            geometry_reasons.push(format!(
                "动作 {} 穿透深度 {:.4} > 阈值 {:.4}",
                ar.action, ar.candidate.max_penetration_depth, config.max_penetration_depth
            ));
        }
        if ar.retained {
            retained_actions += 1;
            if config.retained_must_not_regress && !ar.delta.improved_or_equal {
                geometry_reasons.push(format!(
                    "保留动作 {} 相对基准退化：相交三角 Δ{} 持续帧 Δ{} 深度 {:.4}→{:.4}",
                    ar.action,
                    ar.delta.intersecting_triangles_peak_delta,
                    ar.delta.persistent_frames_max_delta,
                    ar.delta.max_penetration_depth_before,
                    ar.delta.max_penetration_depth_after
                ));
            }
        }
    }
    let geometry_passed = geometry_reasons.is_empty();
    let geometry_detection = GeometryDetection {
        status: "executed".to_string(),
        executed: true,
        passed: geometry_passed,
        reasons: geometry_reasons.clone(),
        evaluated_actions: action_results.len(),
        retained_actions,
        camera_aligned,
        candidate_max_intersecting_triangles: max_tris,
        candidate_max_persistent_frames: max_persist,
        candidate_max_penetration_depth: max_depth,
        candidate_max_affected_vertices: max_affected,
        candidate_worst_frame_paths: worst_paths.clone(),
    };

    // 视觉评审（与几何检测状态分开记录）
    let request = VisualReviewRequest {
        action: config
            .actions
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "static".into()),
        frame_index: None,
        views: renders_candidate.clone(),
        worst_frame_png: worst_paths.first().cloned(),
        object_ids: candidate_doc.objects.iter().map(|o| o.id.clone()).collect(),
        prompt: config.visual_prompt.clone(),
    };
    let visual_review = match reviewer {
        Some(r) => r.review(&request),
        None => visual_reviewer_from_env().review(&request),
    };
    let visual_pass: Option<bool> = if visual_review.status == VisualReviewStatus::Executed {
        let blocking = visual_review.issues.iter().any(|i| {
            matches!(
                i.severity.to_ascii_lowercase().as_str(),
                "high" | "critical" | "blocking"
            )
        });
        Some(!blocking)
    } else {
        None
    };
    if visual_pass == Some(false) {
        let blocking: Vec<&VisualIssue> = visual_review
            .issues
            .iter()
            .filter(|i| {
                matches!(
                    i.severity.to_ascii_lowercase().as_str(),
                    "high" | "critical" | "blocking"
                )
            })
            .collect();
        reasons.push(format!("视觉评审发现 {} 个阻断级问题", blocking.len()));
    }
    if config.require_visual_review && visual_review.status != VisualReviewStatus::Executed {
        reasons.push(format!(
            "要求视觉评审但未执行：{}",
            visual_review
                .reason
                .clone()
                .unwrap_or_else(|| "未配置".into())
        ));
    }
    if !geometry_passed {
        reasons.extend(geometry_reasons.clone());
    }
    let accepted = geometry_passed
        && visual_pass != Some(false)
        && (!config.require_visual_review || visual_pass.is_some());

    let parent_for_rollback = baseline_rev.clone();
    let mut rolled_back = false;
    let mut rollback_revision = None;
    let mut rollback_reverted_to = None;
    let decision;
    let mut latest_after = store.current_revision.clone();
    if accepted {
        decision = "accepted".to_string();
    } else {
        decision = "rolled_back".to_string();
        // 回滚当前 revision 到基准（生成新 revision，保留历史）；候选编辑与记录保留可查/可再次回退。
        let new_rev = mgr
            .rollback_to(&parent_for_rollback, "feedback-loop")
            .map_err(|e| e.message)?;
        rollback_revision = Some(new_rev.id.clone());
        rollback_reverted_to = Some(parent_for_rollback.clone());
        latest_after = new_rev.id.clone();
        rolled_back = true;
    }
    let candidate_status_after = match candidate_id {
        Some(cid) => mgr.load_store().ok().and_then(|s| {
            s.candidates
                .get(cid)
                .map(|c| format!("{:?}", c.status).to_lowercase())
        }),
        None => None,
    };

    let report = FeedbackReport {
        schema_version: 1,
        round: config.round,
        candidate_id: candidate_id.map(|s| s.to_string()),
        candidate_status_before,
        candidate_status_after,
        baseline_revision: baseline_rev,
        candidate_revision: candidate_revision_label,
        latest_revision_before: latest_before,
        latest_revision_after: latest_after,
        output_dir: config.output_dir.to_string_lossy().to_string(),
        baseline_geometry_path: baseline_geom.to_string_lossy().to_string(),
        candidate_geometry_path: candidate_geom.to_string_lossy().to_string(),
        camera_alignments,
        renders_baseline,
        renders_candidate,
        image_diffs,
        mesh_diff,
        action_results,
        geometry_detection,
        visual_review: visual_review.clone(),
        visual_issues: visual_review.issues.clone(),
        visual_pass,
        decision,
        accepted,
        rolled_back,
        rollback_revision,
        rollback_reverted_to,
        reasons,
        image_diff_totals: totals,
    };
    let report_path = config.output_dir.join("feedback-report.json");
    std::fs::write(
        &report_path,
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(report)
}

/// 在命令层使用：把反馈报告保存为 `<output_dir>/feedback-report-<round>.json`。
pub fn save_round_report(report: &FeedbackReport, path: &Path) -> Result<(), String> {
    if let Some(p) = path.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    std::fs::write(
        path,
        serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

/// 便捷 JSON 值：供命令层返回精简摘要。
pub fn report_summary(report: &FeedbackReport) -> Value {
    serde_json::json!({
        "round": report.round, "decision": report.decision, "accepted": report.accepted, "rolled_back": report.rolled_back,
        "rollback_revision": report.rollback_revision, "candidate_revision": report.candidate_revision,
        "latest_revision_before": report.latest_revision_before, "latest_revision_after": report.latest_revision_after,
        "geometry_status": report.geometry_detection.status, "geometry_passed": report.geometry_detection.passed,
        "visual_review_status": report.visual_review.status.as_str(), "visual_review_reason": report.visual_review.reason,
        "reasons": report.reasons,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual::StaticVisualReviewer;
    use serde_json::json;
    use studio_geometry::GeometryObject;

    fn box_obj(id: &str, center: [f32; 3], half: [f32; 3]) -> GeometryObject {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for cz in [-half[2], half[2]] {
            for cy in [-half[1], half[1]] {
                for cx in [-half[0], half[0]] {
                    vertices.extend_from_slice(&[center[0] + cx, center[1] + cy, center[2] + cz]);
                }
            }
        }
        for f in [
            [0u32, 1, 3, 0, 3, 2],
            [4, 6, 7, 4, 7, 5],
            [0, 4, 5, 0, 5, 1],
            [2, 3, 7, 2, 7, 6],
            [0, 2, 6, 0, 6, 4],
            [1, 5, 7, 1, 7, 3],
        ] {
            indices.extend_from_slice(&f);
        }
        GeometryObject {
            id: id.into(),
            name: id.into(),
            kind: "mesh".into(),
            vertices,
            indices,
            normals: vec![],
            uvs: vec![],
            material: Some("mat:cloth".into()),
            skin: None,
        }
    }

    fn base_doc(cloak_y: f32) -> GeometryDocument {
        let mut doc = GeometryDocument::new();
        doc.add_material(synth_material("mat:cloth")).unwrap();
        doc.objects
            .push(box_obj("obj:body", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        doc.objects
            .push(box_obj("obj:cloak", [0.0, cloak_y, 0.0], [0.5, 0.5, 0.5]));
        doc.validate().unwrap();
        doc
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "studio-feedback-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn init_mgr(dir: &Path, doc: &GeometryDocument) -> RevisionManager {
        std::fs::create_dir_all(dir).unwrap();
        let mgr = RevisionManager::new(dir.join("revisions.json"));
        mgr.ensure_init("test").unwrap();
        let cand = "cand-init";
        mgr.fork(cand, None, "test").unwrap();
        for o in &doc.objects {
            mgr.edit_object(cand, &o.id, serde_json::to_value(o).unwrap(), None, vec![])
                .unwrap();
        }
        mgr.commit(cand).unwrap();
        mgr
    }

    fn config(dir: &Path) -> FeedbackConfig {
        let mut c = FeedbackConfig::new(dir);
        c.cameras = canonical_views(96, 96);
        c.art_reference_cameras = c.cameras.clone();
        c.pairs = vec![("obj:body".into(), "obj:cloak".into())];
        c.actions = vec![
            ActionSpec {
                name: "swing".into(),
                frames: 4,
                moving_object: Some("obj:cloak".into()),
                total_offset: [0.0, -1.0, 0.0],
                retained: false,
            },
            ActionSpec {
                name: "idle".into(),
                frames: 2,
                moving_object: None,
                total_offset: [0.0, 0.0, 0.0],
                retained: true,
            },
        ];
        c.max_penetration_depth = 0.05;
        c
    }

    #[test]
    fn clean_candidate_is_accepted_with_renders_and_visual_not_executed() {
        let dir = tmp("accept");
        let mgr = init_mgr(&dir.join("ws"), &base_doc(2.4));
        mgr.fork("cand-good", None, "test").unwrap();
        let good = box_obj("obj:cloak", [0.0, 3.2, 0.0], [0.5, 0.5, 0.5]);
        mgr.edit_object(
            "cand-good",
            "obj:cloak",
            serde_json::to_value(&good).unwrap(),
            None,
            vec![],
        )
        .unwrap();
        let cfg = config(&dir.join("out"));
        let rep = evaluate_feedback_round(&mgr, Some("cand-good"), None, &cfg).unwrap();
        assert_eq!(rep.decision, "accepted", "{:?}", rep.reasons);
        assert!(!rep.rolled_back);
        assert_eq!(rep.geometry_detection.status, "executed");
        assert!(rep.geometry_detection.passed);
        assert_eq!(rep.visual_review.status, VisualReviewStatus::NotExecuted);
        assert!(rep.visual_review.reason.is_some());
        assert_eq!(rep.renders_candidate.len(), 3);
        assert_eq!(rep.image_diffs.len(), 3);
        assert!(!rep.mesh_diff.identical);
        assert!(rep
            .action_results
            .iter()
            .any(|a| a.action == "idle" && a.retained));
        assert!(Path::new(&rep.renders_candidate[0].path).is_file());
        assert!(Path::new(&cfg.output_dir.join("feedback-report.json")).is_file());
    }

    #[test]
    fn bad_candidate_rolls_back_and_marks_visual_separately() {
        let dir = tmp("reject");
        let mgr = init_mgr(&dir.join("ws"), &base_doc(2.4));
        let before = mgr.load_store().unwrap().current_revision.clone();
        mgr.fork("cand-bad", None, "test").unwrap();
        let bad = box_obj("obj:cloak", [0.0, 0.8, 0.0], [0.5, 0.5, 0.5]);
        mgr.edit_object(
            "cand-bad",
            "obj:cloak",
            serde_json::to_value(&bad).unwrap(),
            None,
            vec![],
        )
        .unwrap();
        let reviewer = StaticVisualReviewer::new(vec![VisualIssue {
            id: "v1".into(),
            object_id: Some("obj:cloak".into()),
            view: "front".into(),
            frame_index: Some(0),
            location: "下摆中央".into(),
            region: [0.3, 0.4, 0.7, 0.9],
            severity: "medium".into(),
            description: "衣摆与躯干重叠".into(),
            suggestion: "上移斗篷或缩小下摆".into(),
        }]);
        let cfg = {
            let mut c = config(&dir.join("out"));
            c.max_persistent_frames = 0;
            c.actions[0].frames = 3;
            c.actions[0].total_offset = [0.0; 3];
            c
        };
        let rep = evaluate_feedback_round(&mgr, Some("cand-bad"), Some(&reviewer), &cfg).unwrap();
        assert_eq!(rep.decision, "rolled_back", "{:?}", rep.reasons);
        assert!(rep.rolled_back);
        assert!(!rep.accepted);
        assert!(!rep.geometry_detection.passed);
        assert_eq!(rep.geometry_detection.status, "executed");
        assert_eq!(rep.visual_review.status, VisualReviewStatus::Executed);
        assert_eq!(rep.visual_issues.len(), 1);
        assert_eq!(rep.visual_pass, Some(true)); // medium 非阻断，几何仍是独立拒绝原因
        let after_state = mgr.state_at(None).unwrap();
        let cloak: GeometryObject =
            serde_json::from_value(after_state.objects["obj:cloak"].payload.clone()).unwrap();
        let min_y = cloak
            .vertices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|v| v[1])
            .fold(f32::INFINITY, f32::min);
        assert!(
            (min_y - 1.9).abs() < 1e-4,
            "应为基准位置(y=2.4)的斗篷, min_y={min_y}"
        );
        let store = mgr.load_store().unwrap();
        assert_ne!(store.current_revision, before);
        assert!(
            store.candidates.contains_key("cand-bad"),
            "失败候选保留可追溯"
        );
        assert_eq!(rep.rollback_reverted_to.as_deref(), Some(before.as_str()));
    }

    #[test]
    fn require_visual_without_service_fails_and_records_reason() {
        let dir = tmp("needvisual");
        let mgr = init_mgr(&dir.join("ws"), &base_doc(4.0));
        let mut cfg = config(&dir.join("out"));
        cfg.require_visual_review = true;
        cfg.actions.clear();
        let rep = evaluate_feedback_round(&mgr, None, None, &cfg).unwrap();
        assert_eq!(rep.decision, "rolled_back");
        assert!(rep.geometry_detection.passed);
        assert_eq!(rep.visual_review.status, VisualReviewStatus::NotExecuted);
        assert!(rep.reasons.iter().any(|r| r.contains("视觉评审")));
        let _ = json!({});
    }
}
