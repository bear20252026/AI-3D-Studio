//! M3 统一命令层。
//!
//! `commands.json` 是唯一命令定义来源：CLI（`studio commands` / `studio tool`）、
//! MCP 服务（`studio-mcp` 的 `tools/list` / `tools/call`）与 Python SDK（读取同一
//! `commands.json`）共享命令名、描述、输入 schema、传输类型（host / local）与副作用标记。
//!
//! - `transport = host`：通过 Studio 协议 v1 发给 `studiod`（MCP 可经 `--endpoint` 转发）；
//! - `transport = local`：直接执行几何读写、revision 候选版本与隔离脚本；
//! - 所有本地错误返回结构化 `{code, message, details}`，不 panic。

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

mod render_bridge;
mod scene_store;

use studio_characters::{
    build_character, report_json_summary, run_character_stress, ten_finger_action, BodyType,
};
use studio_creators::{default_registry, pipeline_summary, run_creation_pipeline};
use studio_geometry::{demo_character_document, make_sword_mesh, GeometryDocument};
use studio_revisions::{RevisionManager, RevisionStore};
use studio_script::{run_python_script, ScriptPolicy};
use studio_validation::{
    canonical_views, evaluate_feedback_round, report_summary, save_round_report, ActionSpec,
    CameraSpec, FeedbackConfig, StaticVisualReviewer, VisualIssue, VisualReviewer,
};

/// 内嵌命令清单（CLI / MCP / Python SDK 共用）。
pub const COMMANDS_JSON: &str = include_str!("../commands.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandSpec {
    pub name: String,
    pub description: String,
    pub transport: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub requires_session: bool,
    #[serde(default)]
    pub mutating: bool,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandRegistry {
    pub schema_version: u32,
    pub protocol_version: u32,
    pub commands: Vec<CommandSpec>,
}

static REGISTRY: OnceLock<CommandRegistry> = OnceLock::new();

/// 解析并缓存内嵌命令清单。
pub fn registry() -> &'static CommandRegistry {
    REGISTRY.get_or_init(|| {
        serde_json::from_str::<CommandRegistry>(COMMANDS_JSON)
            .expect("commands.json 必须是合法命令清单")
    })
}

/// 命令清单 JSON（`studio commands` 输出与 Python SDK 对比使用）。
pub fn registry_value() -> Value {
    serde_json::to_value(registry()).expect("serialize registry")
}

pub fn find(name: &str) -> Option<&'static CommandSpec> {
    registry().commands.iter().find(|c| c.name == name)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub details: Value,
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            details: json!({}),
        }
    }
    pub fn with_details(code: &str, message: impl Into<String>, details: Value) -> Self {
        Self {
            code: code.to_string(),
            message: message.into(),
            details,
        }
    }
}
impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for CommandError {}
impl From<studio_revisions::RevisionError> for CommandError {
    fn from(e: studio_revisions::RevisionError) -> Self {
        Self::with_details(&e.code, e.message, e.details)
    }
}
impl From<studio_script::ScriptError> for CommandError {
    fn from(e: studio_script::ScriptError) -> Self {
        Self::new(&e.code, e.message)
    }
}
impl From<studio_scene::SceneError> for CommandError {
    fn from(e: studio_scene::SceneError) -> Self {
        Self::with_details(&e.code, e.message, Value::Null)
    }
}

fn parse<T: DeserializeOwned>(params: &Value) -> Result<T, CommandError> {
    serde_json::from_value(params.clone())
        .map_err(|e| CommandError::new("invalid_argument", format!("参数解析失败: {e}")))
}

fn req_str(params: &Value, key: &str) -> Result<String, CommandError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::new("invalid_argument", format!("缺少字符串参数: {key}")))
}

fn opt_str(params: &Value, key: &str) -> Option<String> {
    params
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

fn resolve_path(root: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        root.join(p)
    }
}

fn store_path(root: &Path, params: &Value) -> PathBuf {
    match opt_str(params, "store") {
        Some(s) => resolve_path(root, &s),
        None => root.join("revisions.json"),
    }
}

/// 执行本地命令（几何 / revision / 脚本 / 端到端演示）。
pub fn execute_local(work_root: &Path, name: &str, params: &Value) -> Result<Value, CommandError> {
    match name {
        "geometry.read" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let doc = GeometryDocument::read(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            Ok(json!({
                "path": path.display().to_string(),
                "objects": doc.list_objects(),
                "bones": doc.bones_summary(),
                "materials": doc.materials,
                "document": doc,
            }))
        }
        "geometry.create_document" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let doc =
                demo_character_document().map_err(|e| CommandError::new("geometry_invalid", e))?;
            doc.write_atomic(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            Ok(
                json!({"path": path.display().to_string(), "objects": doc.list_objects(), "bones": doc.bones_summary(), "materials": doc.materials}),
            )
        }
        "geometry.write_mesh" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let mut doc = if path.exists() {
                GeometryDocument::read(&path)
                    .map_err(|e| CommandError::new("geometry_invalid", e))?
            } else {
                GeometryDocument::new()
            };
            let id = req_str(params, "id")?;
            let mesh_name = opt_str(params, "name").unwrap_or_else(|| id.clone());
            let vertices: Vec<f32> = parse(
                params
                    .get("vertices")
                    .ok_or_else(|| CommandError::new("invalid_argument", "缺少 vertices"))?,
            )?;
            let indices: Vec<u32> = parse(
                params
                    .get("indices")
                    .ok_or_else(|| CommandError::new("invalid_argument", "缺少 indices"))?,
            )?;
            let normals: Vec<f32> = match params.get("normals") {
                Some(v) if !v.is_null() => parse(v)?,
                _ => vec![],
            };
            let uvs: Vec<f32> = match params.get("uvs") {
                Some(v) if !v.is_null() => parse(v)?,
                _ => vec![],
            };
            let material = opt_str(params, "material");
            doc.write_mesh(&id, &mesh_name, vertices, indices, normals, uvs, material)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            doc.write_atomic(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            let obj = doc
                .get_object(&id)
                .map_err(|e| CommandError::new("geometry_invalid", e))?
                .clone();
            Ok(json!({"path": path.display().to_string(), "object": obj}))
        }
        "geometry.add_sword" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let mut doc = GeometryDocument::read(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            let obj_id = opt_str(params, "object_id").unwrap_or_else(|| "obj:weapon:sword".into());
            let obj_name = opt_str(params, "name").unwrap_or_else(|| "Sword".into());
            let mut sword = make_sword_mesh(&obj_name);
            sword.id = obj_id.clone();
            doc.add_object(sword)
                .map_err(|e| CommandError::new("geometry_conflict", e))?;
            if let Some(bone) = opt_str(params, "bone_id") {
                doc.bind_object_to_bone(&obj_id, &bone)
                    .map_err(|e| CommandError::new("geometry_invalid", e))?;
            }
            doc.write_atomic(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            let summary = doc.list_objects().into_iter().find(|o| o.id == obj_id);
            Ok(json!({"path": path.display().to_string(), "object": summary}))
        }
        "geometry.bind_bone" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let object_id = req_str(params, "object_id")?;
            let bone_id = req_str(params, "bone_id")?;
            let mut doc = GeometryDocument::read(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            doc.bind_object_to_bone(&object_id, &bone_id)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            doc.write_atomic(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            let summary = doc.list_objects().into_iter().find(|o| o.id == object_id);
            Ok(
                json!({"path": path.display().to_string(), "object": summary, "bone_deps": doc.object_bone_dependencies(&object_id).unwrap_or_default()}),
            )
        }
        "geometry.list_objects" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let doc = GeometryDocument::read(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            Ok(json!({"path": path.display().to_string(), "objects": doc.list_objects()}))
        }
        "geometry.list_skeleton" => {
            let path = resolve_path(work_root, &req_str(params, "path")?);
            let doc = GeometryDocument::read(&path)
                .map_err(|e| CommandError::new("geometry_invalid", e))?;
            Ok(
                json!({"path": path.display().to_string(), "bones": doc.bones_summary(), "materials": doc.materials}),
            )
        }
        "revision.init" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let author = opt_str(params, "author").unwrap_or_else(|| "cli".into());
            let store = mgr.ensure_init(&author)?;
            Ok(store_summary(&store))
        }
        "revision.fork" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let cand = mgr.fork(
                &req_str(params, "candidate_id")?,
                opt_str(params, "base_revision").as_deref(),
                &opt_str(params, "author").unwrap_or_else(|| "cli".into()),
            )?;
            Ok(serde_json::to_value(cand).unwrap_or(Value::Null))
        }
        "revision.edit_object" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let deps: Vec<String> = match params.get("bone_deps") {
                Some(v) if !v.is_null() => parse(v)?,
                _ => vec![],
            };
            let payload = params
                .get("payload")
                .cloned()
                .ok_or_else(|| CommandError::new("invalid_argument", "缺少 payload"))?;
            let cand = mgr.edit_object(
                &req_str(params, "candidate_id")?,
                &req_str(params, "object_id")?,
                payload,
                opt_str(params, "base_object_hash"),
                deps,
            )?;
            Ok(serde_json::to_value(cand).unwrap_or(Value::Null))
        }
        "revision.edit_bone" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let payload = params
                .get("payload")
                .cloned()
                .ok_or_else(|| CommandError::new("invalid_argument", "缺少 payload"))?;
            let cand = mgr.edit_bone(
                &req_str(params, "candidate_id")?,
                &req_str(params, "bone_id")?,
                payload,
                opt_str(params, "base_bone_hash"),
            )?;
            Ok(serde_json::to_value(cand).unwrap_or(Value::Null))
        }
        "revision.commit" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let res = mgr.commit(&req_str(params, "candidate_id")?)?;
            Ok(serde_json::to_value(res).unwrap_or(Value::Null))
        }
        "revision.rollback" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let rev = mgr.rollback_to(
                &req_str(params, "revision_id")?,
                &opt_str(params, "author").unwrap_or_else(|| "cli".into()),
            )?;
            Ok(serde_json::to_value(rev).unwrap_or(Value::Null))
        }
        "revision.rollback_candidate" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            let cand = mgr.rollback_candidate(&req_str(params, "candidate_id")?)?;
            Ok(serde_json::to_value(cand).unwrap_or(Value::Null))
        }
        "revision.show" => {
            let mgr = RevisionManager::new(store_path(work_root, params));
            if let Some(rev_id) = opt_str(params, "revision_id") {
                let rev = mgr.status(Some(&rev_id))?;
                Ok(serde_json::to_value(rev).unwrap_or(Value::Null))
            } else {
                let store = mgr.load_store()?;
                Ok(store_summary(&store))
            }
        }
        "script.run" => {
            let root = resolve_path(work_root, &req_str(params, "root")?);
            let script = req_str(params, "script")?;
            let mut policy = ScriptPolicy::new(root);
            if let Some(v) = params.get("allowed_paths") {
                if !v.is_null() {
                    policy.allowed_paths = parse(v)?;
                }
            }
            if let Some(v) = params.get("writable_paths") {
                if !v.is_null() {
                    policy.writable_paths = parse(v)?;
                }
            }
            if let Some(v) = params.get("allow_network").and_then(Value::as_bool) {
                policy.allow_network = v;
            }
            if let Some(v) = params.get("memory_mb").and_then(Value::as_u64) {
                policy.memory_mb = v;
            }
            if let Some(v) = params.get("timeout_ms").and_then(Value::as_u64) {
                policy.timeout_ms = v;
            }
            let result = run_python_script(&policy, &script)?;
            Ok(serde_json::to_value(result).unwrap_or(Value::Null))
        }
        "demo.sword_lifecycle" => demo_sword_lifecycle(work_root, params),
        "scene.load" => scene_store::load(work_root, params),
        "scene.inspect" => scene_store::inspect(work_root),
        "scene.export_glb" => scene_store::export_glb_command(work_root, params),
        "scene.render_headless" => scene_render_headless(work_root, params),
        "scene.revision_fork" => scene_store::revision_fork(work_root, params),
        "scene.revision_edit_object" => scene_store::revision_edit_object(work_root, params),
        "scene.revision_commit" => scene_store::revision_commit(work_root, params),
        "scene.revision_rollback" => scene_store::revision_rollback(work_root, params),
        "scene.revision_show" => scene_store::revision_show(work_root, params),
        "feedback.round" => feedback_round(work_root, params),
        "feedback.render" => feedback_render(work_root, params),
        "visual.status" => visual_status(),
        "character.stress" => {
            let dir = resolve_path(work_root, &req_str(params, "output_dir")?);
            let rep = run_character_stress(&dir)
                .map_err(|e| CommandError::new("character_stress_failed", e))?;
            Ok(report_json_summary(&rep))
        }
        "creation.generators" => {
            let reg =
                default_registry().map_err(|e| CommandError::new("creator_registry_failed", e))?;
            Ok(json!({"generators": reg.list()}))
        }
        "creation.pipeline" => {
            let generator_id = req_str(params, "generator_id")?;
            let out_dir = resolve_path(work_root, &req_str(params, "output_dir")?);
            let gen_params = params.get("params").cloned().unwrap_or_else(|| json!({}));
            let reg =
                default_registry().map_err(|e| CommandError::new("creator_registry_failed", e))?;
            let rep = run_creation_pipeline(&reg, &generator_id, &gen_params, &out_dir)
                .map_err(|e| CommandError::new("creation_failed", e))?;
            Ok(pipeline_summary(&rep))
        }
        "character.ten_fingers" => {
            let frames = params.get("frames").and_then(Value::as_u64).unwrap_or(6) as u32;
            let body = match opt_str(params, "body_type").as_deref() {
                Some("slim") => BodyType::Slim,
                Some("heavy") => BodyType::Heavy,
                _ => BodyType::Standard,
            };
            let mut build = build_character(body)
                .map_err(|e| CommandError::new("character_build_failed", e))?;
            build.equip_all();
            Ok(serde_json::to_value(ten_finger_action(&build, frames)).unwrap_or(Value::Null))
        }
        other => Err(CommandError::new(
            "unknown_command",
            format!("未知本地命令: {other}"),
        )),
    }
}

fn feedback_cameras(params: &Value) -> (Vec<CameraSpec>, Vec<CameraSpec>) {
    let w = params.get("width").and_then(Value::as_u64).unwrap_or(256) as u32;
    let h = params.get("height").and_then(Value::as_u64).unwrap_or(256) as u32;
    let refs = canonical_views(w, h);
    let cams = refs.clone();
    let _ = params;
    (cams, refs)
}

fn parse_camera_specs(params: &Value) -> Vec<CameraSpec> {
    let (cams, _) = feedback_cameras(params);
    if let Some(arr) = params.get("art_reference").and_then(Value::as_array) {
        let mut out = cams.clone();
        for (i, v) in arr.iter().enumerate() {
            if let Ok(spec) = serde_json::from_value::<CameraSpec>(v.clone()) {
                if i < out.len() {
                    out[i] = spec;
                } else {
                    out.push(spec);
                }
            }
        }
        return out;
    }
    cams
}

fn visual_status() -> Result<Value, CommandError> {
    let configured = studio_validation::visual_endpoint_configured();
    let (provider, reason) = if configured {
        ("http-json", "已配置 HTTP JSON 视觉评审端点；仅在 feedback.round 调用时发起请求，未在状态查询中执行评审")
    } else {
        (
            "unconfigured",
            "未配置视觉评审服务：STUDIO_VISUAL_REVIEW_ENDPOINT 未设置或为空；视觉评审未执行",
        )
    };
    // 不返回 endpoint 字符串，避免其中可能携带的 key / query 泄露。
    Ok(json!({
        "status": "not_executed", "executed": false, "provider": provider, "reason": reason,
        "endpoint_configured": configured, "transport": if configured { Some("http-json") } else { None },
        "credential_configured": std::env::var("STUDIO_VISUAL_REVIEW_API_KEY").map(|v| !v.trim().is_empty()).unwrap_or(false),
    }))
}

fn feedback_render(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let path = resolve_path(work_root, &req_str(params, "geometry_path")?);
    let out_dir = resolve_path(work_root, &req_str(params, "output_dir")?);
    std::fs::create_dir_all(&out_dir).map_err(|e| CommandError::new("io", e.to_string()))?;
    let doc =
        GeometryDocument::read(&path).map_err(|e| CommandError::new("geometry_invalid", e))?;
    let (cams, refs) = feedback_cameras(params);
    let tol = params
        .get("camera_tolerance")
        .and_then(Value::as_f64)
        .unwrap_or(0.01) as f32;
    let art = parse_camera_specs(params);
    let mut renders = Vec::new();
    let mut alignments = Vec::new();
    for cam in &cams {
        let reference = art
            .iter()
            .find(|r| r.name == cam.name)
            .or_else(|| refs.iter().find(|r| r.name == cam.name))
            .cloned()
            .unwrap_or_else(|| cam.clone());
        alignments.push(studio_validation::align_camera(&reference, cam, tol));
        let p = out_dir.join(format!("{}.png", cam.name));
        let out = studio_validation::render_document_png(cam, &doc, &p)
            .map_err(|e| CommandError::new("render_failed", e))?;
        renders.push(out);
    }
    Ok(
        json!({"geometry_path": path.display().to_string(), "cameras": cams, "camera_alignments": alignments, "renders": renders, "all_aligned": alignments.iter().all(|a| a.aligned)}),
    )
}

fn scene_render_headless(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let doc = scene_store::current_scene(work_root)?;
    let out_path = match params.get("output_path").and_then(Value::as_str) {
        Some(p) => resolve_path(work_root, p),
        None => {
            let dir = match params.get("output_dir").and_then(Value::as_str) {
                Some(d) => resolve_path(work_root, d),
                None => work_root.join("scene-renders"),
            };
            std::fs::create_dir_all(&dir)
                .map_err(|e| CommandError::new("io", format!("创建渲染目录失败: {e}")))?;
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            dir.join(format!("scene-{stamp}.png"))
        }
    };
    render_bridge::render_scene_document(&doc, params, &out_path)
}

fn feedback_round(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let revisions = match (opt_str(params, "revisions_path"), opt_str(params, "store")) {
        (Some(p), _) | (None, Some(p)) => resolve_path(work_root, &p),
        (None, None) => store_path(work_root, params),
    };
    let out_dir = resolve_path(work_root, &req_str(params, "output_dir")?);
    let mgr = RevisionManager::new(&revisions);
    let round = params.get("round").and_then(Value::as_u64).unwrap_or(1) as u32;
    let (cams, refs) = feedback_cameras(params);
    let mut cfg = FeedbackConfig::new(&out_dir);
    cfg.round = round;
    cfg.cameras = cams;
    cfg.art_reference_cameras = parse_camera_specs(params);
    let _ = refs;
    if let Some(v) = params.get("camera_tolerance").and_then(Value::as_f64) {
        cfg.camera_tolerance = v as f32;
    }
    if let Some(arr) = params.get("pairs").and_then(Value::as_array) {
        for p in arr {
            let pair = if let Some(a) = p.as_array() {
                if a.len() >= 2 {
                    (
                        a[0].as_str().unwrap_or("").to_string(),
                        a[1].as_str().unwrap_or("").to_string(),
                    )
                } else {
                    continue;
                }
            } else if let (Some(a), Some(b)) = (
                p.get("a").and_then(Value::as_str),
                p.get("b").and_then(Value::as_str),
            ) {
                (a.to_string(), b.to_string())
            } else {
                continue;
            };
            if !pair.0.is_empty() && !pair.1.is_empty() {
                cfg.pairs.push(pair);
            }
        }
    }
    if let Some(arr) = params.get("actions").and_then(Value::as_array) {
        for a in arr {
            let name = a
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("action")
                .to_string();
            let frames = a.get("frames").and_then(Value::as_u64).unwrap_or(1) as u32;
            let moving_object = a
                .get("moving_object")
                .and_then(Value::as_str)
                .map(|s| s.to_string());
            let mut total_offset = [0.0f32; 3];
            if let Some(o) = a.get("total_offset").and_then(Value::as_array) {
                for i in 0..3.min(o.len()) {
                    total_offset[i] = o[i].as_f64().unwrap_or(0.0) as f32;
                }
            }
            let retained = a.get("retained").and_then(Value::as_bool).unwrap_or(false);
            cfg.actions.push(ActionSpec {
                name,
                frames,
                moving_object,
                total_offset,
                retained,
            });
        }
    }
    if let Some(v) = params
        .get("max_intersecting_triangles")
        .and_then(Value::as_u64)
    {
        cfg.max_intersecting_triangles = v as usize;
    }
    if let Some(v) = params.get("max_persistent_frames").and_then(Value::as_u64) {
        cfg.max_persistent_frames = v as usize;
    }
    if let Some(v) = params.get("max_penetration_depth").and_then(Value::as_f64) {
        cfg.max_penetration_depth = v as f32;
    }
    if let Some(v) = params
        .get("retained_must_not_regress")
        .and_then(Value::as_bool)
    {
        cfg.retained_must_not_regress = v;
    }
    if let Some(v) = params.get("require_visual_review").and_then(Value::as_bool) {
        cfg.require_visual_review = v;
    }
    cfg.visual_prompt = params
        .get("visual_prompt")
        .and_then(Value::as_str)
        .map(|s| s.to_string());

    let static_reviewer: Option<StaticVisualReviewer> = match params.get("visual_issues") {
        Some(v) if v.is_array() => {
            let issues: Vec<VisualIssue> = serde_json::from_value(v.clone()).map_err(|e| {
                CommandError::new("invalid_argument", format!("visual_issues 无效: {e}"))
            })?;
            Some(StaticVisualReviewer::new(issues))
        }
        _ => None,
    };
    let reviewer: Option<&dyn VisualReviewer> =
        static_reviewer.as_ref().map(|r| r as &dyn VisualReviewer);
    let candidate_id = opt_str(params, "candidate_id");
    let rep = evaluate_feedback_round(&mgr, candidate_id.as_deref(), reviewer, &cfg)
        .map_err(|e| CommandError::new("feedback_failed", e))?;
    let report_path = out_dir.join(format!("feedback-report-round{:02}.json", round));
    save_round_report(&rep, &report_path).map_err(|e| CommandError::new("io", e))?;
    let mut out = report_summary(&rep);
    if let Some(o) = out.as_object_mut() {
        o.insert(
            "report_path".into(),
            json!(report_path.display().to_string()),
        );
        o.insert("output_dir".into(), json!(out_dir.display().to_string()));
        o.insert(
            "candidate_geometry_path".into(),
            json!(rep.candidate_geometry_path),
        );
        o.insert("renders_candidate".into(), json!(rep.renders_candidate));
        o.insert("image_diff_totals".into(), json!(rep.image_diff_totals));
        o.insert("mesh_diff".into(), json!(rep.mesh_diff));
        o.insert("camera_alignments".into(), json!(rep.camera_alignments));
        o.insert("geometry_detection".into(), json!(rep.geometry_detection));
        o.insert("visual_review".into(), json!(rep.visual_review));
        o.insert("action_results".into(), json!(rep.action_results.iter().map(|a| json!({
            "action": a.action, "retained": a.retained, "frames": a.frames,
            "baseline": {"intersecting_triangles_peak": a.baseline.intersecting_triangles_peak, "persistent_frames_max": a.baseline.persistent_frames_max, "max_penetration_depth": a.baseline.max_penetration_depth, "affected_vertices_peak": a.baseline.affected_vertices_peak},
            "candidate": {"intersecting_triangles_peak": a.candidate.intersecting_triangles_peak, "persistent_frames_max": a.candidate.persistent_frames_max, "max_penetration_depth": a.candidate.max_penetration_depth, "affected_vertices_peak": a.candidate.affected_vertices_peak, "worst_frame_path": a.candidate.worst_frame_path},
            "delta": a.delta,
        })).collect::<Vec<_>>()));
        o.insert("rollback_revision".into(), json!(rep.rollback_revision));
        // M4 无头 wgpu 截图：基于候选几何生成评审输入；无 adapter 时记 not_executed，
        // 不冒充渲染成功，也不阻断既有软件渲染 / 碰撞链路。
        let headless_dir = out_dir.join("headless");
        let mut headless_renders: Vec<Value> = Vec::new();
        match GeometryDocument::read(Path::new(&rep.candidate_geometry_path)) {
            Ok(candidate_doc) => {
                for cam in &cfg.cameras {
                    let p = headless_dir.join(format!("{}.png", cam.name));
                    match render_bridge::render_geometry_view(&candidate_doc, cam, &p, &json!({})) {
                        Ok(outcome) => headless_renders.push(outcome.to_value()),
                        Err(e) => headless_renders.push(
                            json!({"status": "failed", "error": e.code, "message": e.message}),
                        ),
                    }
                }
            }
            Err(e) => headless_renders
                .push(json!({"status": "failed", "message": format!("候选几何读取失败: {e}")})),
        }
        o.insert("headless_renders_candidate".into(), json!(headless_renders));
    }
    Ok(out)
}

fn store_summary(store: &RevisionStore) -> Value {
    json!({
        "current_revision": store.current_revision,
        "revisions": store.revisions.values().map(|r| json!({
            "id": r.id, "parent": r.parent, "author": r.author, "source_candidate": r.source_candidate,
            "rolled_back_to": r.rolled_back_to, "object_ids": r.state.objects.keys().collect::<Vec<_>>(),
            "bone_ids": r.state.bones.keys().collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "candidates": store.candidates.values().map(|c| json!({
            "id": c.id, "base_revision": c.base_revision, "author": c.author, "status": c.status,
            "edited_objects": c.edits.keys().collect::<Vec<_>>(), "edited_bones": c.bone_edits.keys().collect::<Vec<_>>(),
            "conflicts": c.conflicts, "committed_revision": c.committed_revision,
            "attempts": c.attempts.len(),
        })).collect::<Vec<_>>(),
        "write_log_count": store.write_log.len(),
    })
}

/// 端到端演示：生成剑 → 绑定 hand_r → 保存并重载 → 提交候选 revision → 回滚到父 revision。
fn demo_sword_lifecycle(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let root = match opt_str(params, "root") {
        Some(r) => resolve_path(work_root, &r),
        None => work_root.to_path_buf(),
    };
    std::fs::create_dir_all(&root)
        .map_err(|e| CommandError::new("io", format!("创建演示目录失败: {e}")))?;
    let geom_path = root.join("character.geom.json");
    let store_path = root.join("revisions.json");
    let candidate_id = opt_str(params, "candidate_id").unwrap_or_else(|| "cand-sword".into());
    let object_id = opt_str(params, "object_id").unwrap_or_else(|| "obj:weapon:sword".into());
    let bone_id = opt_str(params, "bone_id").unwrap_or_else(|| "bone:hand_r".into());

    // 1) 基础角色文档 + 生成剑 + 绑定手部
    let mut doc =
        demo_character_document().map_err(|e| CommandError::new("geometry_invalid", e))?;
    let mut sword = make_sword_mesh("Sword");
    sword.id = object_id.clone();
    doc.add_object(sword)
        .map_err(|e| CommandError::new("geometry_invalid", e))?;
    doc.bind_object_to_bone(&object_id, &bone_id)
        .map_err(|e| CommandError::new("geometry_invalid", e))?;
    doc.write_atomic(&geom_path)
        .map_err(|e| CommandError::new("geometry_invalid", e))?;

    // 2) 重载并校验绑定
    let reloaded =
        GeometryDocument::read(&geom_path).map_err(|e| CommandError::new("geometry_invalid", e))?;
    let reloaded_obj = reloaded
        .get_object(&object_id)
        .map_err(|e| CommandError::new("geometry_invalid", e))?
        .clone();
    let deps = reloaded
        .object_bone_dependencies(&object_id)
        .map_err(|e| CommandError::new("geometry_invalid", e))?;
    if deps != vec![bone_id.clone()] {
        return Err(CommandError::new(
            "demo_failed",
            format!("重载后骨骼绑定不一致: {deps:?}"),
        ));
    }

    // 3) revision 单一写端：初始化、fork、把剑对象与骨骼绑定写入候选并提交
    let mgr = RevisionManager::new(&store_path);
    mgr.ensure_init("demo")?;
    let store = mgr.load_store()?;
    let parent = store.current_revision.clone();
    let cand_name = if store.candidates.contains_key(&candidate_id) {
        format!(
            "{candidate_id}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        )
    } else {
        candidate_id.clone()
    };
    mgr.fork(&cand_name, None, "demo")?;
    // 把骨骼与剑对象一起作为基准内容提交（若当前 revision 尚无 hand_r，则候选内也编辑骨骼）。
    if !mgr.state_at(None)?.bones.contains_key(&bone_id) {
        let bone_payload = json!({"id": bone_id, "name": "hand_r", "parent": "bone:spine"});
        mgr.edit_bone(&cand_name, &bone_id, bone_payload, None)?;
    }
    let payload = serde_json::to_value(&reloaded_obj)
        .map_err(|e| CommandError::new("internal", e.to_string()))?;
    mgr.edit_object(&cand_name, &object_id, payload, None, deps.clone())?;
    let commit = mgr.commit(&cand_name)?;
    let committed_revision = commit.revision.id.clone();

    // 4) 从新 revision 状态重载对象，再回滚到父 revision
    let state_after = mgr.state_at(Some(&committed_revision))?;
    let stored_after = state_after
        .objects
        .get(&object_id)
        .cloned()
        .ok_or_else(|| CommandError::new("demo_failed", "提交后的 revision 状态缺少剑对象"))?;
    let rollback = mgr.rollback_to(&parent, "demo")?;
    let state_after_rollback = mgr.state_at(Some(&rollback.id))?;
    let sword_after_rollback = state_after_rollback.objects.contains_key(&object_id);

    Ok(json!({
        "ok": true,
        "geometry_path": geom_path.display().to_string(),
        "revisions_path": store_path.display().to_string(),
        "candidate": cand_name,
        "object": reloaded.list_objects().into_iter().find(|o| o.id == object_id),
        "bone_deps": deps,
        "committed_revision": committed_revision,
        "stored_object_hash": stored_after.content_hash,
        "parent_revision": parent,
        "rollback_revision": rollback.id,
        "rollback_of": rollback.rolled_back_to,
        "sword_present_after_rollback": sword_after_rollback,
        "geometry_bytes_sha256": studio_revisions::content_hash(&serde_json::to_value(&reloaded).unwrap_or(Value::Null)),
    }))
}

/// 调用 host 协议命令（Unix socket 或 Windows named pipe；统一通过 `studio-transport`）。
pub fn host_call(endpoint: &str, name: &str, args: &Value) -> Result<Value, CommandError> {
    let spec = find(name)
        .ok_or_else(|| CommandError::new("unknown_command", format!("未知命令: {name}")))?;
    let method = spec.method.clone().ok_or_else(|| {
        CommandError::new("invalid_command", format!("命令 {name} 未声明 method"))
    })?;
    let mut params = args.clone();
    let session_id = params
        .get("session_id")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    if let Some(obj) = params.as_object_mut() {
        obj.remove("session_id");
    }
    if name == "hello" && params.get("client_protocol_version").is_none() {
        params = json!({"client_protocol_version": 1, "client": {"name": "studio-mcp", "version": env!("CARGO_PKG_VERSION")}});
    }
    let req_id = format!(
        "req-mcp{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let envelope = json!({
        "protocol_version": 1,
        "request_id": req_id,
        "session_id": session_id,
        "method": method,
        "params": params,
    });
    let line = serde_json::to_string(&envelope)
        .map_err(|e| CommandError::new("internal", e.to_string()))?;
    let raw = studio_transport::roundtrip_ndjson(endpoint, &line, Duration::from_secs(10))
        .map_err(|e| {
            CommandError::new(
                "daemon_unavailable",
                format!("host 端点 {endpoint} 通信失败: {e}"),
            )
        })?;
    let resp: Value = serde_json::from_str(raw.trim()).map_err(|e| {
        CommandError::new("malformed_response", format!("host 响应不是合法 JSON: {e}"))
    })?;
    if resp.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let err = resp.get("error").cloned().unwrap_or(Value::Null);
        Err(CommandError::with_details(
            err.get("code")
                .and_then(Value::as_str)
                .unwrap_or("internal"),
            err.get("message")
                .and_then(Value::as_str)
                .unwrap_or("host 返回错误"),
            err.get("details").cloned().unwrap_or(json!({})),
        ))
    }
}

/// 统一执行入口：本地命令直接执行；host 命令在提供 endpoint 时转发。
pub fn execute_tool(
    work_root: &Path,
    endpoint: Option<&str>,
    name: &str,
    args: &Value,
) -> Result<Value, CommandError> {
    let spec = find(name)
        .ok_or_else(|| CommandError::new("unknown_command", format!("未知命令: {name}")))?;
    if spec.transport == "host" {
        let ep = endpoint.ok_or_else(|| {
            CommandError::new(
                "host_endpoint_missing",
                format!(
                    "命令 {name} 需要 --endpoint 指向 studiod 的 Unix socket 或 Windows named pipe"
                ),
            )
        })?;
        host_call(ep, name, args)
    } else {
        execute_local(work_root, name, args)
    }
}

/// CLI / MCP / SDK 共享的输入 schema 校验（仅检查 required 字段）。
pub fn validate_args(spec: &CommandSpec, args: &Value) -> Result<(), CommandError> {
    if let Some(required) = spec.input_schema.get("required").and_then(Value::as_array) {
        for key in required.iter().filter_map(Value::as_str) {
            if args.get(key).map(Value::is_null).unwrap_or(true) {
                return Err(CommandError::new(
                    "invalid_argument",
                    format!("命令 {} 缺少必填参数 {}", spec.name, key),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "studio-cmd-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn registry_is_valid_and_shared() {
        let reg = registry();
        assert_eq!(reg.protocol_version, 1);
        assert!(reg.commands.len() >= 20);
        for c in &reg.commands {
            assert!(
                c.transport == "host" || c.transport == "local",
                "{}",
                c.name
            );
            assert!(
                c.input_schema.get("type").and_then(Value::as_str) == Some("object"),
                "{}",
                c.name
            );
        }
        let names: Vec<&str> = reg.commands.iter().map(|c| c.name.as_str()).collect();
        for need in [
            "hello",
            "metrics",
            "geometry.add_sword",
            "geometry.bind_bone",
            "revision.commit",
            "script.run",
            "demo.sword_lifecycle",
            "scene.load",
            "scene.inspect",
            "scene.render_headless",
            "scene.revision_commit",
            "scene.revision_rollback",
        ] {
            assert!(names.contains(&need), "缺少命令 {need}");
        }
    }

    #[test]
    fn sword_bind_save_reload_rollback_via_unified_commands() {
        let root = tmp_root("demo");
        let res = execute_local(&root, "demo.sword_lifecycle", &json!({})).unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["bone_deps"], json!(["bone:hand_r"]));
        assert_eq!(res["sword_present_after_rollback"], false);
        assert!(res["committed_revision"]
            .as_str()
            .unwrap()
            .starts_with("rev-"));
        assert!(res["rollback_of"].is_string());
        let geom = GeometryDocument::read(&root.join("character.geom.json")).unwrap();
        assert_eq!(
            geom.object_bone_dependencies("obj:weapon:sword").unwrap(),
            vec!["bone:hand_r"]
        );
        // 统一命令层逐步调用也一致：list_objects 可读。
        let listed = execute_local(
            &root,
            "geometry.list_objects",
            &json!({"path": "character.geom.json"}),
        )
        .unwrap();
        assert!(listed["objects"]
            .as_array()
            .unwrap()
            .iter()
            .any(|o| o["id"] == "obj:weapon:sword"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn geometry_commands_create_document_write_mesh_and_bind() {
        let root = tmp_root("geom");
        execute_local(
            &root,
            "geometry.create_document",
            &json!({"path": "c.geom.json"}),
        )
        .unwrap();
        execute_local(
            &root,
            "geometry.write_mesh",
            &json!({
                "path": "c.geom.json", "id": "obj:test:tri", "name": "Tri",
                "vertices": [0.0,0.0,0.0, 1.0,0.0,0.0, 0.0,1.0,0.0],
                "indices": [0,1,2],
                "normals": [0.0,0.0,1.0, 0.0,0.0,1.0, 0.0,0.0,1.0],
                "uvs": [0.0,0.0, 1.0,0.0, 0.0,1.0],
                "material": "mat:steel"
            }),
        )
        .unwrap();
        let bound = execute_local(
            &root,
            "geometry.bind_bone",
            &json!({"path": "c.geom.json", "object_id": "obj:test:tri", "bone_id": "bone:hand_r"}),
        )
        .unwrap();
        assert_eq!(bound["bone_deps"], json!(["bone:hand_r"]));
        let read = execute_local(&root, "geometry.read", &json!({"path": "c.geom.json"})).unwrap();
        assert!(read["document"]["objects"].as_array().unwrap().len() == 1);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn revision_commands_conflict_preserves_candidate() {
        let root = tmp_root("rev");
        execute_local(&root, "revision.init", &json!({"author":"test"})).unwrap();
        // 先在 main 上提交基础 hand_r 骨骼（rev-1），作为两个独立候选的公共基准。
        execute_local(&root, "revision.fork", &json!({"candidate_id":"seed"})).unwrap();
        execute_local(&root, "revision.edit_bone", &json!({"candidate_id":"seed","bone_id":"bone:hand_r","payload":{"pos":[0.28,1.1,0.0]}})).unwrap();
        let seed =
            execute_local(&root, "revision.commit", &json!({"candidate_id":"seed"})).unwrap();
        assert_eq!(seed["revision"]["id"], "rev-1");
        // 候选 A 修改共享骨骼 hand_r 并提交（rev-2）。
        execute_local(
            &root,
            "revision.fork",
            &json!({"candidate_id":"a","base_revision":"rev-1"}),
        )
        .unwrap();
        execute_local(
            &root,
            "revision.edit_bone",
            &json!({"candidate_id":"a","bone_id":"bone:hand_r","payload":{"pos":[0.3,1.2,0.0]}}),
        )
        .unwrap();
        let a = execute_local(&root, "revision.commit", &json!({"candidate_id":"a"})).unwrap();
        assert_eq!(a["revision"]["id"], "rev-2");
        // 候选 B 仍基于 rev-1，编辑依赖 hand_r 的剑对象 → 同骨骼依赖冲突，拒绝且候选保留。
        execute_local(
            &root,
            "revision.fork",
            &json!({"candidate_id":"b","base_revision":"rev-1"}),
        )
        .unwrap();
        execute_local(&root, "revision.edit_object", &json!({"candidate_id":"b","object_id":"obj:sword","payload":{"v":1},"bone_deps":["bone:hand_r"]})).unwrap();
        let err =
            execute_local(&root, "revision.commit", &json!({"candidate_id":"b"})).unwrap_err();
        assert_eq!(err.code, "revision_conflict");
        assert!(err.details["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |c| c["code"] == "shared_bone_dependency_conflict" && c["bone_id"] == "bone:hand_r"
            ));
        let shown = execute_local(&root, "revision.show", &json!({})).unwrap();
        let cand = shown["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == "b")
            .unwrap();
        assert_eq!(cand["status"], "rejected");
        assert_eq!(cand["edited_objects"], json!(["obj:sword"]));
        assert_eq!(shown["current_revision"], "rev-2");
        // 回退候选后重新基于当前版本 fork 合并。
        let reset = execute_local(
            &root,
            "revision.rollback_candidate",
            &json!({"candidate_id":"b"}),
        )
        .unwrap();
        assert_eq!(reset["status"], "active");
        execute_local(
            &root,
            "revision.fork",
            &json!({"candidate_id":"b2","base_revision":"rev-2"}),
        )
        .unwrap();
        execute_local(&root, "revision.edit_object", &json!({"candidate_id":"b2","object_id":"obj:sword","payload":{"v":1},"bone_deps":["bone:hand_r"]})).unwrap();
        let committed =
            execute_local(&root, "revision.commit", &json!({"candidate_id":"b2"})).unwrap();
        assert_eq!(committed["revision"]["id"], "rev-3");
        let rb = execute_local(
            &root,
            "revision.rollback",
            &json!({"revision_id":"rev-2","author":"test"}),
        )
        .unwrap();
        assert_eq!(rb["rolled_back_to"], "rev-2");
        assert_eq!(rb["id"], "rev-4");
        assert!(rb["state"]["objects"].get("obj:sword").is_none());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn script_run_command_reports_isolation_fields() {
        let root = tmp_root("script");
        let res = execute_local(
            &root,
            "script.run",
            &json!({
                "root": "sandbox", "script": "open('a.txt','w').write('hi')\nprint('ok')\n",
                "writable_paths": ["."], "timeout_ms": 15000
            }),
        )
        .unwrap();
        assert_eq!(
            res["exit_code"], 0,
            "script.run failed on this platform: stderr={} timed_out={}",
            res["stderr"], res["timed_out"]
        );
        assert_eq!(res["policy"]["process_isolated"], true);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn visual_status_reports_configuration_without_leaking_endpoint_or_key() {
        let st = visual_status().unwrap();
        assert_eq!(st["status"], "not_executed");
        assert_eq!(st["executed"], false);
        let configured = st["endpoint_configured"].as_bool().unwrap();
        assert_eq!(
            st["provider"],
            if configured {
                "http-json"
            } else {
                "unconfigured"
            }
        );
        assert!(
            st.get("endpoint").is_none(),
            "must not expose endpoint string"
        );
        assert!(st.get("api_key").is_none(), "must not expose api key");
        let text = st.to_string();
        assert!(!text.contains("STUDIO_VISUAL_REVIEW_API_KEY="));
    }

    fn lilia_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../output/Lilia-Contact.humanoit")
    }

    fn minimal_triangle_doc() -> studio_scene::SceneDocument {
        use studio_scene::*;
        SceneDocument {
            schema_version: SCENE_SCHEMA_VERSION,
            source: SceneSource {
                path: None,
                format: SourceFormat::Glb,
                sha256: String::new(),
                bytes: 0,
                loaded_at_utc: String::new(),
            },
            meshes: vec![SceneMesh {
                id: "m1".into(),
                name: "tri".into(),
                kind: "mesh".into(),
                vertices: vec![-0.5, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0],
                indices: vec![0, 1, 2],
                normals: vec![0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0],
                uvs: vec![],
                material: None,
                skin: None,
                morph_target_ids: vec![],
                extras: json!({}),
            }],
            materials: vec![],
            skeleton: None,
            morph_targets: vec![],
            animations: vec![],
            attachments: vec![],
            contract: SceneContract::default(),
        }
    }

    #[test]
    fn scene_load_inspect_commit_rollback_hot_update_e2e() {
        let root = tmp_root("scene-e2e");
        let lilia = lilia_path();
        if !lilia.is_file() {
            eprintln!("Lilia 归档不存在，跳过");
            return;
        }
        let before = std::fs::read(&lilia).unwrap();

        let load = execute_local(&root, "scene.load", &json!({ "path": lilia })).unwrap();
        assert_eq!(load["summary"]["mesh_count"], 156);
        assert_eq!(load["summary"]["vertex_count"], 196_920);
        assert!(load["load"]["elapsed_ms"].is_number());
        assert!(load["load"]["rss_bytes"].is_number());
        let baseline = load["revision"]["baseline_revision"]
            .as_str()
            .unwrap()
            .to_string();

        let doc = scene_store::current_scene(&root).unwrap();
        let mesh = doc.meshes[0].clone();
        let object_id = mesh.id.clone();
        let mut payload = serde_json::to_value(&mesh).unwrap();
        payload["name"] = json!(format!("{}-v2", mesh.name));

        execute_local(
            &root,
            "scene.revision_fork",
            &json!({ "candidate_id": "cand-1" }),
        )
        .unwrap();
        execute_local(
            &root,
            "scene.revision_edit_object",
            &json!({
                "candidate_id": "cand-1",
                "object_id": object_id,
                "payload": payload,
            }),
        )
        .unwrap();
        let commit = execute_local(
            &root,
            "scene.revision_commit",
            &json!({ "candidate_id": "cand-1" }),
        )
        .unwrap();
        assert!(commit["revision"]["id"]
            .as_str()
            .unwrap()
            .starts_with("rev-"));

        let after = execute_local(&root, "scene.inspect", &json!({})).unwrap();
        let changed = after["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == object_id)
            .unwrap();
        assert!(changed["name"].as_str().unwrap().ends_with("-v2"));

        execute_local(
            &root,
            "scene.revision_rollback",
            &json!({ "revision_id": baseline }),
        )
        .unwrap();
        let restored = execute_local(&root, "scene.inspect", &json!({})).unwrap();
        let orig = restored["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == object_id)
            .unwrap();
        assert_eq!(orig["name"], json!(mesh.name));

        // 只读保护：来源归档字节未被改动。
        let after_bytes = std::fs::read(&lilia).unwrap();
        assert_eq!(after_bytes, before);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn scene_load_reports_warm_cache_hit() {
        let root = tmp_root("scene-cache");
        let lilia = lilia_path();
        if !lilia.is_file() {
            eprintln!("Lilia 归档不存在，跳过");
            return;
        }
        let cache_dir = root.join("cache");
        let first = execute_local(
            &root,
            "scene.load",
            &json!({ "path": lilia, "cache_dir": cache_dir }),
        )
        .unwrap();
        assert_eq!(first["load"]["cache_hit"], false);
        let second = execute_local(
            &root,
            "scene.load",
            &json!({ "path": lilia, "cache_dir": cache_dir }),
        )
        .unwrap();
        assert_eq!(second["load"]["cache_hit"], true);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn scene_render_headless_reports_adapter_or_clear_no_adapter() {
        let root = tmp_root("scene-render");
        let lilia = lilia_path();
        if !lilia.is_file() {
            eprintln!("Lilia 归档不存在，跳过");
            return;
        }
        execute_local(&root, "scene.load", &json!({ "path": lilia })).unwrap();
        let out = root.join("shot.png");
        match execute_local(
            &root,
            "scene.render_headless",
            &json!({ "output_path": out, "width": 64, "height": 64 }),
        ) {
            Ok(v) => {
                assert_eq!(v["status"], "executed");
                assert_eq!(v["width"], 64);
                assert_eq!(v["height"], 64);
                let path = Path::new(v["path"].as_str().unwrap());
                assert!(path.is_file());
                assert!(v["adapter"]["name"].is_string());
            }
            Err(e) => assert_eq!(e.code, "no_adapter"),
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn headless_bridge_synthetic_triangle_or_no_adapter() {
        let root = tmp_root("bridge");
        let doc = minimal_triangle_doc();
        let out = root.join("tri.png");
        match render_bridge::render_scene_document(
            &doc,
            &json!({ "width": 32, "height": 32 }),
            &out,
        ) {
            Ok(v) => {
                assert_eq!(v["status"], "executed");
                assert!(out.is_file());
            }
            Err(e) => assert_eq!(e.code, "no_adapter"),
        }
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn feedback_round_attaches_headless_renders() {
        let root = tmp_root("fb-headless");
        execute_local(&root, "revision.init", &json!({ "author": "test" })).unwrap();
        let out = execute_local(
            &root,
            "feedback.round",
            &json!({ "output_dir": "out", "width": 96, "height": 96 }),
        )
        .unwrap();
        let renders = out["headless_renders_candidate"].as_array().unwrap();
        assert_eq!(renders.len(), 3);
        for r in renders {
            let status = r["status"].as_str().unwrap();
            assert!(matches!(status, "executed" | "not_executed" | "failed"));
        }
        let _ = std::fs::remove_dir_all(root);
    }
}
