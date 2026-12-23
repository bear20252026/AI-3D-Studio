//! 工作根持久化的原生 `SceneStore`（Issue #13 Phase 4 Live AI Wiring）。
//!
//! 职责：
//! - 持有 `studio-scene::SceneDocument` 当前热状态；`scene.load` 加载后写入，
//!   同时把文档骨架（来源 / 材质 / 骨骼 / 附件 / 契约）落盘到 `<work_root>/scene-state.json`，
//!   网格 payload 随 `studio-revisions` 存储（`<work_root>/scene-revisions.json`）持久化；
//! - fork / edit / commit / rollback 后按 revision 状态热更新当前原生场景，并回写持久化状态；
//! - 新进程（CLI 一次性调用 / MCP 重连）可从工作根恢复 SceneStore，`scene.inspect`、
//!   `scene.render_headless` 与 revision 联动命令无需同一进程内先调用 `scene.load`。
//!
//! 边界（见 `docs/reports/phase4-live-wiring.md`）：当前把每个网格作为 revision
//! 对象 payload（SceneMesh JSON）跟踪；骨骼 / 蒙皮 / morph / 动画的 revision
//! 联动尚未建模。

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use serde::Deserialize;
use serde::Serialize;
use serde_json::Value;
use studio_platform::current_process_metrics;
use studio_revisions::{RevisionManager, RevisionState};
use studio_scene::cache::{lookup, read_source_file};
use studio_scene::{
    export_glb, CacheOptions, SceneDocument, SceneError, SceneMesh, SourceFormat,
    SCENE_SCHEMA_VERSION,
};

use crate::CommandError;

const REVISION_FILE: &str = "scene-revisions.json";
const STATE_FILE: &str = "scene-state.json";
const BASELINE_CANDIDATE: &str = "baseline";

/// 落盘的 SceneStore 状态（文档骨架 + 元信息；网格以 revision 状态为准）。
#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedState {
    doc: SceneDocument,
    cache_enabled: bool,
    cache_hit: Option<bool>,
    elapsed_ms: Option<u64>,
    rss_bytes: Option<u64>,
    baseline_revision: Option<String>,
}

/// 进程内 SceneStore 可变状态。
struct SceneStoreState {
    state_path: PathBuf,
    revision_path: PathBuf,
    scene: SceneDocument,
    cache_enabled: bool,
    cache_hit: Option<bool>,
    elapsed_ms: Option<u64>,
    rss_bytes: Option<u64>,
    baseline_revision: Option<String>,
}

fn state_path(work_root: &Path) -> PathBuf {
    work_root.join(STATE_FILE)
}

fn revision_path(work_root: &Path) -> PathBuf {
    work_root.join(REVISION_FILE)
}

fn lock_store() -> MutexGuard<'static, Option<SceneStoreState>> {
    static STORE: OnceLock<Mutex<Option<SceneStoreState>>> = OnceLock::new();
    let mutex = STORE.get_or_init(|| Mutex::new(None));
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn map_scene_error(e: SceneError) -> CommandError {
    CommandError::with_details(&e.code, e.message, Value::Null)
}

fn opts_from_params(work_root: &Path, params: &Value) -> Result<CacheOptions, CommandError> {
    let cache_dir = params
        .get("cache_dir")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| resolve_path(work_root, s));
    let enabled = params
        .get("enable_cache")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    Ok(CacheOptions {
        enabled,
        cache_dir,
        schema_version: SCENE_SCHEMA_VERSION,
        max_source_bytes: 512 * 1024 * 1024,
    })
}

fn resolve_path(root: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        p
    } else {
        root.join(p)
    }
}

/// 把 revision 状态中的对象 payload 重建为当前场景网格。
fn rebuild_from_state(
    scene: &mut SceneDocument,
    state: &RevisionState,
) -> Result<(), CommandError> {
    let mut meshes = Vec::with_capacity(state.objects.len());
    for obj in state.objects.values() {
        let mesh: SceneMesh = serde_json::from_value(obj.payload.clone()).map_err(|e| {
            CommandError::new("scene_state_invalid", format!("网格 payload 解析失败: {e}"))
        })?;
        meshes.push(mesh);
    }
    scene.meshes = meshes;
    Ok(())
}

impl SceneStoreState {
    fn persist(&self) -> Result<(), CommandError> {
        let persisted = PersistedState {
            doc: self.scene.clone(),
            cache_enabled: self.cache_enabled,
            cache_hit: self.cache_hit,
            elapsed_ms: self.elapsed_ms,
            rss_bytes: self.rss_bytes,
            baseline_revision: self.baseline_revision.clone(),
        };
        let bytes = serde_json::to_vec_pretty(&persisted)
            .map_err(|e| CommandError::new("internal", e.to_string()))?;
        std::fs::write(&self.state_path, bytes)
            .map_err(|e| CommandError::new("io", format!("写入 SceneStore 状态失败: {e}")))
    }
}

/// 从工作根恢复 SceneStore；无持久化状态时返回 `None`。
fn restore(work_root: &Path) -> Option<SceneStoreState> {
    let state_path = state_path(work_root);
    let revision_path = revision_path(work_root);
    let bytes = std::fs::read(&state_path).ok()?;
    let persisted: PersistedState = serde_json::from_slice(&bytes).ok()?;
    let mgr = RevisionManager::new(&revision_path);
    let current = mgr.state_at(None).ok()?;
    let mut scene = persisted.doc;
    rebuild_from_state(&mut scene, &current).ok()?;
    Some(SceneStoreState {
        state_path,
        revision_path,
        scene,
        cache_enabled: persisted.cache_enabled,
        cache_hit: persisted.cache_hit,
        elapsed_ms: persisted.elapsed_ms,
        rss_bytes: persisted.rss_bytes,
        baseline_revision: persisted.baseline_revision,
    })
}

/// 取锁并在进程内无状态时从工作根恢复；仍无状态则报错。
fn acquire(work_root: &Path) -> Result<MutexGuard<'static, Option<SceneStoreState>>, CommandError> {
    let mut guard = lock_store();
    if guard.is_none() {
        *guard = restore(work_root);
    }
    if guard.is_none() {
        return Err(CommandError::new(
            "scene_not_loaded",
            "尚未加载场景，请先调用 scene.load",
        ));
    }
    Ok(guard)
}

/// `scene.load`：只读加载来源场景，写入 SceneStore 并提交基准 revision。
pub fn load(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let raw = params
        .get("path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::new("invalid_argument", "缺少字符串参数: path"))?;
    let path = resolve_path(work_root, raw);
    if !path.is_file() {
        return Err(CommandError::new(
            "scene_not_found",
            format!("场景文件不存在: {}", path.display()),
        ));
    }
    let opts = opts_from_params(work_root, params)?;

    let started = Instant::now();
    let (_bytes, source_sha256, source_len) = read_source_file(&path).map_err(map_scene_error)?;
    let format = SourceFormat::from_path(&path);

    let cached = lookup::<SceneDocument>(&opts, &source_sha256, format, source_len)
        .map_err(map_scene_error)?;
    let cache_hit = cached.is_some();
    let doc = match cached {
        Some(doc) => doc,
        None => studio_scene::load_auto(&path, &opts, &mut |_| {}).map_err(map_scene_error)?,
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    let metrics = current_process_metrics();

    // 重置绑定的 revision 存储：新场景重新提交基准。
    let rev_path = revision_path(work_root);
    if rev_path.exists() {
        std::fs::remove_file(&rev_path)
            .map_err(|e| CommandError::new("io", format!("清理旧 revision 存储失败: {e}")))?;
    }
    let mgr = RevisionManager::new(&rev_path);
    mgr.ensure_init("scene")?;
    mgr.fork(BASELINE_CANDIDATE, None, "scene")?;
    for mesh in &doc.meshes {
        let payload =
            serde_json::to_value(mesh).map_err(|e| CommandError::new("internal", e.to_string()))?;
        mgr.edit_object(BASELINE_CANDIDATE, &mesh.id, payload, None, Vec::new())?;
    }
    let baseline = mgr.commit(BASELINE_CANDIDATE)?;
    let baseline_revision = Some(baseline.revision.id.clone());

    let state = SceneStoreState {
        state_path: state_path(work_root),
        revision_path: rev_path,
        scene: doc,
        cache_enabled: opts.enabled,
        cache_hit: Some(cache_hit),
        elapsed_ms: Some(elapsed_ms),
        rss_bytes: Some(metrics.rss_bytes),
        baseline_revision,
    };
    state.persist()?;

    let mut guard = lock_store();
    *guard = Some(state);
    Ok(inspect_value(
        guard.as_ref().expect("刚写入的 store 必须存在"),
    ))
}

/// `scene.inspect`：读取当前 SceneStore 热状态。
pub fn inspect(work_root: &Path) -> Result<Value, CommandError> {
    let guard = acquire(work_root)?;
    let state = guard.as_ref().expect("acquire 已保证存在");
    Ok(inspect_value(state))
}

fn inspect_value(state: &SceneStoreState) -> Value {
    let doc = &state.scene;
    let mgr = RevisionManager::new(&state.revision_path);
    let store = mgr.load_store().ok();
    let revision = match mgr.state_at(None) {
        Ok(rs) => serde_json::json!({
            "current_revision": store.as_ref().map(|s| s.current_revision.clone()).unwrap_or_default(),
            "baseline_revision": state.baseline_revision.clone(),
            "object_ids": rs.objects.keys().cloned().collect::<Vec<_>>(),
        }),
        Err(e) => serde_json::json!({ "error": e.message }),
    };
    let materials: Vec<Value> = doc
        .materials
        .iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id, "name": m.name, "shader": m.shader,
                "base_color": m.base_color, "metallic": m.metallic,
                "roughness": m.roughness, "opacity": m.opacity,
            })
        })
        .collect();
    let meshes: Vec<Value> = doc
        .meshes
        .iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id, "name": m.name, "kind": m.kind,
                "vertices": m.vertex_count(), "indices": m.triangle_count(),
                "material": m.material, "skin": m.skin.is_some(),
                "morph_target_ids": m.morph_target_ids,
            })
        })
        .collect();
    let skeleton = doc.skeleton.as_ref().map(|s| {
        serde_json::json!({
            "name": s.name,
            "bones": s.bones.iter().map(|b| b.id.clone()).collect::<Vec<_>>(),
        })
    });
    serde_json::json!({
        "loaded": true,
        "source": doc.source,
        "summary": {
            "mesh_count": doc.mesh_count(),
            "vertex_count": doc.vertex_count(),
            "triangle_count": doc.triangle_count(),
            "material_count": doc.materials.len(),
            "skeleton_bones": doc.skeleton.as_ref().map(|s| s.bones.len()).unwrap_or(0),
            "morph_targets": doc.morph_targets.len(),
            "animations": doc.animations.len(),
            "attachments": doc.attachments.len(),
        },
        "materials": materials,
        "meshes": meshes,
        "skeleton": skeleton,
        "contract": doc.contract,
        "revision": revision,
        "load": {
            "cache_enabled": state.cache_enabled,
            "cache_hit": state.cache_hit,
            "elapsed_ms": state.elapsed_ms,
            "rss_bytes": state.rss_bytes,
            "loaded_path": state.scene.source.path,
        },
    })
}

/// `scene.export_glb`：导出当前场景为 GLB。
pub fn export_glb_command(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let out_raw = params
        .get("output_path")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::new("invalid_argument", "缺少字符串参数: output_path"))?;
    let out_path = resolve_path(work_root, out_raw);
    let guard = acquire(work_root)?;
    let state = guard.as_ref().expect("acquire 已保证存在");
    let bytes = export_glb(&state.scene, &out_path).map_err(map_scene_error)?;
    Ok(serde_json::json!({
        "output_path": out_path.display().to_string(),
        "bytes": bytes,
        "mesh_count": state.scene.mesh_count(),
        "vertex_count": state.scene.vertex_count(),
    }))
}

/// `scene.revision_fork`
pub fn revision_fork(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let guard = acquire(work_root)?;
    let state = guard.as_ref().expect("acquire 已保证存在");
    let cand = req_str(params, "candidate_id")?;
    let base = params.get("base_revision").and_then(Value::as_str);
    let author = params
        .get("author")
        .and_then(Value::as_str)
        .unwrap_or("cli");
    let res = RevisionManager::new(&state.revision_path).fork(&cand, base, author)?;
    Ok(serde_json::to_value(res).unwrap_or(Value::Null))
}

/// `scene.revision_edit_object`
pub fn revision_edit_object(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let guard = acquire(work_root)?;
    let state = guard.as_ref().expect("acquire 已保证存在");
    let cand = req_str(params, "candidate_id")?;
    let object_id = req_str(params, "object_id")?;
    let payload = params
        .get("payload")
        .cloned()
        .ok_or_else(|| CommandError::new("invalid_argument", "缺少 payload"))?;
    let base_hash = params
        .get("base_object_hash")
        .and_then(Value::as_str)
        .map(|s| s.to_string());
    let deps: Vec<String> = match params.get("bone_deps") {
        Some(v) if !v.is_null() => serde_json::from_value(v.clone())
            .map_err(|e| CommandError::new("invalid_argument", format!("bone_deps 无效: {e}")))?,
        _ => Vec::new(),
    };
    let res = RevisionManager::new(&state.revision_path)
        .edit_object(&cand, &object_id, payload, base_hash, deps)?;
    Ok(serde_json::to_value(res).unwrap_or(Value::Null))
}

/// `scene.revision_commit`：提交后按新当前 revision 热更新场景并回写持久化状态。
pub fn revision_commit(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let mut guard = acquire(work_root)?;
    let state = guard.as_mut().expect("acquire 已保证存在");
    let cand = req_str(params, "candidate_id")?;
    let mgr = RevisionManager::new(&state.revision_path);
    let res = mgr.commit(&cand)?;
    let current = mgr.state_at(None)?;
    rebuild_from_state(&mut state.scene, &current)?;
    state.persist()?;
    Ok(serde_json::to_value(res).unwrap_or(Value::Null))
}

/// `scene.revision_rollback`：回滚后按目标 revision 热更新场景并回写持久化状态。
pub fn revision_rollback(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let mut guard = acquire(work_root)?;
    let state = guard.as_mut().expect("acquire 已保证存在");
    let revision_id = req_str(params, "revision_id")?;
    let author = params
        .get("author")
        .and_then(Value::as_str)
        .unwrap_or("cli");
    let mgr = RevisionManager::new(&state.revision_path);
    let rev = mgr.rollback_to(&revision_id, author)?;
    let current = mgr.state_at(None)?;
    rebuild_from_state(&mut state.scene, &current)?;
    state.persist()?;
    Ok(serde_json::to_value(rev).unwrap_or(Value::Null))
}

/// `scene.revision_show`
pub fn revision_show(work_root: &Path, params: &Value) -> Result<Value, CommandError> {
    let guard = acquire(work_root)?;
    let state = guard.as_ref().expect("acquire 已保证存在");
    let mgr = RevisionManager::new(&state.revision_path);
    if let Some(rev_id) = params.get("revision_id").and_then(Value::as_str) {
        let rev = mgr.status(Some(rev_id))?;
        Ok(serde_json::to_value(rev).unwrap_or(Value::Null))
    } else {
        let store = mgr.load_store()?;
        Ok(serde_json::json!({
            "current_revision": store.current_revision,
            "baseline_revision": state.baseline_revision,
            "revisions": store.revisions.values().map(|r| serde_json::json!({
                "id": r.id, "parent": r.parent, "author": r.author,
                "source_candidate": r.source_candidate, "rolled_back_to": r.rolled_back_to,
                "object_ids": r.state.objects.keys().collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
            "candidates": store.candidates.values().map(|c| serde_json::json!({
                "id": c.id, "base_revision": c.base_revision, "author": c.author,
                "status": format!("{:?}", c.status),
                "edited_objects": c.edits.keys().collect::<Vec<_>>(),
                "conflicts": c.conflicts, "committed_revision": c.committed_revision,
            })).collect::<Vec<_>>(),
        }))
    }
}

/// 供渲染桥接使用：当前场景文档只读引用（跨进程从工作根恢复）。
pub fn current_scene(work_root: &Path) -> Result<SceneDocument, CommandError> {
    let guard = acquire(work_root)?;
    Ok(guard.as_ref().expect("acquire 已保证存在").scene.clone())
}

fn req_str(params: &Value, key: &str) -> Result<String, CommandError> {
    params
        .get(key)
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| CommandError::new("invalid_argument", format!("缺少字符串参数: {key}")))
}
