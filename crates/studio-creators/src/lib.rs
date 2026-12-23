//! M6 通用创作：生成器注册 / 复用机制 + 非人体物件（程序化提灯、椅子）端到端创作流程。
//!
//! 流程：选择已注册生成器 → 生成几何并 `GeometryDocument::validate` → 原子写盘并重载校验
//! → revision 单一写端 fork / edit_object / commit 候选 → 修改候选生成 variant 并再提交
//! → `rollback_to` 回退到前一版本并校验对象哈希 / 几何 → 多视角无头渲染 + 修改前后图像 diff
//! → 报告落盘。另演示非法候选被几何校验拒绝并保留可追溯。

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Digest;

use studio_geometry::{GeometryDocument, GeometryObject, Material};
use studio_revisions::RevisionManager;
use studio_validation::{canonical_views, diff_images, render_document_png, ImageDiff};

pub type GeneratorResult<T> = Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratedAsset {
    pub generator_id: String,
    pub object_ids: Vec<String>,
    pub material_ids: Vec<String>,
    pub bone_ids: Vec<String>,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub bounds_min: [f32; 3],
    pub bounds_max: [f32; 3],
}

/// 生成器接口：向给定文档追加材质 / 骨骼 / 网格对象（必须经 `GeometryDocument` API 校验）。
pub trait CreatorGenerator: Send + Sync {
    fn id(&self) -> &str;
    fn description(&self) -> &str;
    fn generate(
        &self,
        params: &Value,
        doc: &mut GeometryDocument,
    ) -> GeneratorResult<GeneratedAsset>;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GeneratorInfo {
    pub id: String,
    pub description: String,
}

/// 生成器注册表：按 id 注册 / 复用；重复 id 拒绝；可注入自定义生成器。
#[derive(Default)]
pub struct CreatorRegistry {
    generators: BTreeMap<String, Arc<dyn CreatorGenerator>>,
}

impl CreatorRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn register(&mut self, generator: Arc<dyn CreatorGenerator>) -> GeneratorResult<()> {
        let id = generator.id().trim().to_string();
        if id.is_empty() {
            return Err("生成器 id 不能为空".into());
        }
        if self.generators.contains_key(&id) {
            return Err(format!("生成器已注册: {id}"));
        }
        self.generators.insert(id, generator);
        Ok(())
    }
    pub fn get(&self, id: &str) -> Option<Arc<dyn CreatorGenerator>> {
        self.generators.get(id).cloned()
    }
    pub fn list(&self) -> Vec<GeneratorInfo> {
        self.generators
            .values()
            .map(|g| GeneratorInfo {
                id: g.id().to_string(),
                description: g.description().to_string(),
            })
            .collect()
    }
    pub fn generate(
        &self,
        id: &str,
        params: &Value,
        doc: &mut GeometryDocument,
    ) -> GeneratorResult<GeneratedAsset> {
        let g = self.get(id).ok_or_else(|| format!("生成器未注册: {id}"))?;
        let asset = g.generate(params, doc)?;
        doc.validate()?;
        Ok(asset)
    }
    /// 生成到全新文档并返回资产与文档。
    pub fn generate_document(
        &self,
        id: &str,
        params: &Value,
    ) -> GeneratorResult<(GeometryDocument, GeneratedAsset)> {
        let mut doc = GeometryDocument::new();
        let asset = self.generate(id, params, &mut doc)?;
        Ok((doc, asset))
    }
}

// ---------------- 共用网格工具 ----------------

struct MeshBuilder {
    vertices: Vec<f32>,
    indices: Vec<u32>,
    normals: Vec<f32>,
    uvs: Vec<f32>,
}

impl MeshBuilder {
    fn new() -> Self {
        Self {
            vertices: vec![],
            indices: vec![],
            normals: vec![],
            uvs: vec![],
        }
    }
    fn quad(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) {
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        let nn = [n[0] / l, n[1] / l, n[2] / l];
        let base = (self.vertices.len() / 3) as u32;
        for (i, p) in [a, b, c, d].iter().enumerate() {
            self.vertices.extend_from_slice(p);
            self.normals.extend_from_slice(&nn);
            self.uvs
                .extend_from_slice(&[(i == 1 || i == 2) as u8 as f32, (i >= 2) as u8 as f32]);
        }
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    fn tri(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3]) {
        let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
        let nn = [n[0] / l, n[1] / l, n[2] / l];
        let base = (self.vertices.len() / 3) as u32;
        for p in [a, b, c] {
            self.vertices.extend_from_slice(&p);
            self.normals.extend_from_slice(&nn);
            self.uvs.extend_from_slice(&[0.0, 0.0]);
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }
    fn add_box(&mut self, center: [f32; 3], half: [f32; 3]) {
        let (cx, cy, cz) = (center[0], center[1], center[2]);
        let (hx, hy, hz) = (half[0], half[1], half[2]);
        let p = |sx: f32, sy: f32, sz: f32| [cx + sx * hx, cy + sy * hy, cz + sz * hz];
        // 外法线逆时针（从外部看）
        self.quad(
            p(-1.0, -1.0, 1.0),
            p(1.0, -1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(-1.0, 1.0, 1.0),
        ); // +z
        self.quad(
            p(1.0, -1.0, -1.0),
            p(-1.0, -1.0, -1.0),
            p(-1.0, 1.0, -1.0),
            p(1.0, 1.0, -1.0),
        ); // -z
        self.quad(
            p(1.0, -1.0, 1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, 1.0, -1.0),
            p(1.0, 1.0, 1.0),
        ); // +x
        self.quad(
            p(-1.0, -1.0, -1.0),
            p(-1.0, -1.0, 1.0),
            p(-1.0, 1.0, 1.0),
            p(-1.0, 1.0, -1.0),
        ); // -x
        self.quad(
            p(-1.0, 1.0, 1.0),
            p(1.0, 1.0, 1.0),
            p(1.0, 1.0, -1.0),
            p(-1.0, 1.0, -1.0),
        ); // +y
        self.quad(
            p(-1.0, -1.0, -1.0),
            p(1.0, -1.0, -1.0),
            p(1.0, -1.0, 1.0),
            p(-1.0, -1.0, 1.0),
        ); // -y
    }
    fn add_prism(&mut self, center: [f32; 3], radius: f32, height: f32, sides: usize) {
        let sides = sides.max(3);
        let (cy, hy) = (center[1], height * 0.5);
        let ring = |y: f32, i: usize| {
            let a = (i as f32 / sides as f32) * std::f32::consts::TAU;
            [
                center[0] + radius * a.cos(),
                cy + y,
                center[2] + radius * a.sin(),
            ]
        };
        for i in 0..sides {
            let j = (i + 1) % sides;
            self.quad(ring(-hy, i), ring(-hy, j), ring(hy, j), ring(hy, i));
        }
        // 顶 / 底盖（三角扇）
        let top = [center[0], cy + hy, center[2]];
        let bot = [center[0], cy - hy, center[2]];
        for i in 0..sides {
            let j = (i + 1) % sides;
            self.tri(top, ring(hy, i), ring(hy, j));
            self.tri(bot, ring(-hy, j), ring(-hy, i));
        }
    }
    fn add_cone(&mut self, center: [f32; 3], radius: f32, height: f32, sides: usize) {
        let sides = sides.max(3);
        let apex = [center[0], center[1] + height, center[2]];
        let ring = |i: usize| {
            let a = (i as f32 / sides as f32) * std::f32::consts::TAU;
            [
                center[0] + radius * a.cos(),
                center[1],
                center[2] + radius * a.sin(),
            ]
        };
        for i in 0..sides {
            let j = (i + 1) % sides;
            self.tri(ring(i), ring(j), apex);
            if i == 0 || true { /* 底面扇形 */ }
        }
        for i in 1..sides.saturating_sub(1) {
            self.tri(ring(0), ring(i + 1), ring(i));
        }
    }
    fn finish(self, id: &str, name: &str, material: &str) -> GeometryObject {
        GeometryObject {
            id: id.to_string(),
            name: name.to_string(),
            kind: "mesh".to_string(),
            vertices: self.vertices,
            indices: self.indices,
            normals: self.normals,
            uvs: self.uvs,
            material: Some(material.to_string()),
            skin: None,
        }
    }
}

fn bounds_of(doc: &GeometryDocument) -> ([f32; 3], [f32; 3]) {
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for o in &doc.objects {
        for v in o.vertices.as_chunks::<3>().0 {
            for k in 0..3 {
                min[k] = min[k].min(v[k]);
                max[k] = max[k].max(v[k]);
            }
        }
    }
    if !min[0].is_finite() {
        min = [0.0; 3];
        max = [0.0; 3];
    }
    (min, max)
}

fn ensure_material(doc: &mut GeometryDocument, mat: Material) -> GeneratorResult<()> {
    if doc.materials.iter().any(|m| m.id == mat.id) {
        return Ok(());
    }
    doc.add_material(mat).map_err(|e| e.to_string())
}

// ---------------- 内置生成器 1：提灯（非人物件） ----------------

pub struct LanternGenerator;

impl CreatorGenerator for LanternGenerator {
    fn id(&self) -> &str {
        "lantern"
    }
    fn description(&self) -> &str {
        "程序化非人物件：六角铜制提灯（底座 + 六角灯身 + 顶盖 + 提环），可选 scale / segments。"
    }
    fn generate(
        &self,
        params: &Value,
        doc: &mut GeometryDocument,
    ) -> GeneratorResult<GeneratedAsset> {
        let scale = params.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        if !scale.is_finite() || scale <= 0.05 || scale > 100.0 {
            return Err(format!("lantern scale 非法: {scale}"));
        }
        let sides = params.get("segments").and_then(Value::as_u64).unwrap_or(6) as usize;
        if !(3..=64).contains(&sides) {
            return Err(format!("lantern segments 非法（3..64）: {sides}"));
        }
        ensure_material(
            doc,
            Material {
                id: "mat:lantern_brass".into(),
                name: "LanternBrass".into(),
                base_color: [0.78, 0.55, 0.22, 1.0],
                metallic: 0.85,
                roughness: 0.35,
            },
        )?;
        ensure_material(
            doc,
            Material {
                id: "mat:lantern_glass".into(),
                name: "LanternGlass".into(),
                base_color: [1.0, 0.78, 0.35, 1.0],
                metallic: 0.0,
                roughness: 0.15,
            },
        )?;
        let mut mb = MeshBuilder::new();
        // 底座 / 灯身 / 顶盖 / 提环（全部乘 scale）
        mb.add_box(
            [0.0, 0.05 * scale, 0.0],
            [0.32 * scale, 0.05 * scale, 0.32 * scale],
        );
        mb.add_prism([0.0, 0.42 * scale, 0.0], 0.24 * scale, 0.64 * scale, sides);
        mb.add_cone([0.0, 0.76 * scale, 0.0], 0.34 * scale, 0.22 * scale, sides);
        mb.add_box(
            [-0.12 * scale, 1.08 * scale, 0.0],
            [0.025 * scale, 0.10 * scale, 0.025 * scale],
        );
        mb.add_box(
            [0.12 * scale, 1.08 * scale, 0.0],
            [0.025 * scale, 0.10 * scale, 0.025 * scale],
        );
        mb.add_box(
            [0.0, 1.19 * scale, 0.0],
            [0.145 * scale, 0.025 * scale, 0.025 * scale],
        );
        let obj = mb.finish("obj:lantern", "Lantern", "mat:lantern_glass");
        let asset = GeneratedAsset {
            generator_id: "lantern".into(),
            object_ids: vec![obj.id.clone()],
            material_ids: vec!["mat:lantern_brass".into(), "mat:lantern_glass".into()],
            bone_ids: vec![],
            vertex_count: obj.vertices.len() / 3,
            triangle_count: obj.indices.len() / 3,
            bounds_min: [0.0; 3],
            bounds_max: [0.0; 3],
        };
        doc.add_object(obj).map_err(|e| e.to_string())?;
        let (min, max) = bounds_of(doc);
        Ok(GeneratedAsset {
            bounds_min: min,
            bounds_max: max,
            ..asset
        })
    }
}

// ---------------- 内置生成器 2：椅子（证明生成器复用） ----------------

pub struct ChairGenerator;

impl CreatorGenerator for ChairGenerator {
    fn id(&self) -> &str {
        "chair"
    }
    fn description(&self) -> &str {
        "程序化非人物件：木椅（座面 + 四腿 + 靠背），可选 scale / leg_height。"
    }
    fn generate(
        &self,
        params: &Value,
        doc: &mut GeometryDocument,
    ) -> GeneratorResult<GeneratedAsset> {
        let scale = params.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        if !scale.is_finite() || scale <= 0.05 || scale > 100.0 {
            return Err(format!("chair scale 非法: {scale}"));
        }
        let leg = params
            .get("leg_height")
            .and_then(Value::as_f64)
            .unwrap_or(0.45) as f32;
        if !leg.is_finite() || leg <= 0.05 || leg > 5.0 {
            return Err(format!("chair leg_height 非法: {leg}"));
        }
        ensure_material(
            doc,
            Material {
                id: "mat:wood".into(),
                name: "Wood".into(),
                base_color: [0.45, 0.30, 0.16, 1.0],
                metallic: 0.0,
                roughness: 0.75,
            },
        )?;
        let mut mb = MeshBuilder::new();
        let seat_y = leg * scale;
        mb.add_box(
            [0.0, seat_y + 0.04 * scale, 0.0],
            [0.32 * scale, 0.04 * scale, 0.30 * scale],
        );
        for (x, z) in [
            (-0.26f32, -0.24f32),
            (0.26, -0.24),
            (-0.26, 0.24),
            (0.26, 0.24),
        ] {
            mb.add_box(
                [x * scale, seat_y * 0.5, z * scale],
                [0.035 * scale, seat_y * 0.5, 0.035 * scale],
            );
        }
        mb.add_box(
            [0.0, seat_y + 0.34 * scale, -0.27 * scale],
            [0.32 * scale, 0.30 * scale, 0.035 * scale],
        );
        let obj = mb.finish("obj:chair", "Chair", "mat:wood");
        let asset = GeneratedAsset {
            generator_id: "chair".into(),
            object_ids: vec![obj.id.clone()],
            material_ids: vec!["mat:wood".into()],
            bone_ids: vec![],
            vertex_count: obj.vertices.len() / 3,
            triangle_count: obj.indices.len() / 3,
            bounds_min: [0.0; 3],
            bounds_max: [0.0; 3],
        };
        doc.add_object(obj).map_err(|e| e.to_string())?;
        let (min, max) = bounds_of(doc);
        Ok(GeneratedAsset {
            bounds_min: min,
            bounds_max: max,
            ..asset
        })
    }
}

/// 默认注册表：内置 lantern / chair。
pub fn default_registry() -> GeneratorResult<CreatorRegistry> {
    let mut r = CreatorRegistry::new();
    r.register(Arc::new(LanternGenerator))?;
    r.register(Arc::new(ChairGenerator))?;
    Ok(r)
}

// ---------------- 端到端创作流程 ----------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreationPipelineReport {
    pub schema_version: u32,
    pub generator_id: String,
    pub generator_description: String,
    pub registered_generators: Vec<GeneratorInfo>,
    pub params: Value,
    pub asset: GeneratedAsset,
    pub geometry_path: String,
    pub geometry_sha256: String,
    pub geometry_valid: bool,
    pub geometry_validation_error: Option<String>,
    pub roundtrip_equal: bool,
    pub base_revision: String,
    pub committed_revision: String,
    pub committed_object_hash: String,
    pub variant_revision: String,
    pub variant_object_hash: String,
    pub variant_changed_vertices: usize,
    pub rollback_revision: String,
    pub rolled_back_to: String,
    pub object_present_after_rollback: bool,
    pub rolled_back_object_hash: String,
    pub rollback_state_equals_committed: bool,
    pub invalid_candidate: String,
    pub invalid_candidate_rejected: bool,
    pub invalid_candidate_error: Option<String>,
    pub invalid_candidate_retained: bool,
    pub renders_committed: Vec<studio_validation::RenderOutput>,
    pub renders_rollback: Vec<studio_validation::RenderOutput>,
    pub render_diff: Option<ImageDiff>,
    pub software_render_ms: f64,
    pub report_path: Option<String>,
}

fn scale_object(obj: &GeometryObject, factor: f32) -> GeometryObject {
    let mut out = obj.clone();
    for v in out.vertices.as_chunks_mut::<3>().0 {
        v[0] *= factor;
        v[1] *= factor;
        v[2] *= factor;
    }
    out
}

/// 完整通用创作流程：生成 → 校验 → 落盘重载 → 候选提交 → variant 候选 → 回退 → 非法候选拒绝 → 多视角渲染 + 差异报告。
pub fn run_creation_pipeline(
    registry: &CreatorRegistry,
    generator_id: &str,
    params: &Value,
    work_root: &Path,
) -> GeneratorResult<CreationPipelineReport> {
    let gen = registry
        .get(generator_id)
        .ok_or_else(|| format!("生成器未注册: {generator_id}"))?;
    std::fs::create_dir_all(work_root).map_err(|e| e.to_string())?;
    let out_dir = work_root.join("creation").join(generator_id);
    std::fs::create_dir_all(&out_dir).map_err(|e| e.to_string())?;

    // 1) 生成 + 校验
    let mut doc = GeometryDocument::new();
    let asset = registry.generate(generator_id, params, &mut doc)?;
    let geometry_valid = doc.validate().is_ok();
    let geometry_path = out_dir.join(format!("{generator_id}.geom.json"));
    doc.write_atomic(&geometry_path)?;
    let reloaded = GeometryDocument::read(&geometry_path)?;
    let roundtrip_equal = reloaded == doc;
    let geometry_sha256: String =
        sha2::Sha256::digest(std::fs::read(&geometry_path).map_err(|e| e.to_string())?)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
    let object_id = asset
        .object_ids
        .first()
        .cloned()
        .ok_or_else(|| "生成器未返回对象 ID".to_string())?;

    // 2) revision 单一写端：初始化 + 候选提交
    let store_path = work_root.join("revisions.json");
    let mgr = RevisionManager::new(&store_path);
    let store0 = mgr.ensure_init("creator").map_err(|e| e.message)?;
    let base_revision = store0.current_revision.clone();
    let cand = format!("cand-{generator_id}-base");
    if mgr
        .load_store()
        .map_err(|e| e.message)?
        .candidates
        .contains_key(&cand)
    {
        return Err(format!("演示目录已有同名候选 {cand}，请使用新的工作目录"));
    }
    mgr.fork(&cand, None, "creator").map_err(|e| e.message)?;
    let obj = doc.get_object(&object_id)?.clone();
    let payload = serde_json::to_value(&obj).map_err(|e| e.to_string())?;
    let deps = doc.object_bone_dependencies(&object_id)?;
    mgr.edit_object(&cand, &object_id, payload.clone(), None, deps.clone())
        .map_err(|e| e.message)?;
    let commit1 = mgr.commit(&cand).map_err(|e| e.message)?;
    let committed_revision = commit1.revision.id.clone();
    let committed_state = mgr
        .state_at(Some(&committed_revision))
        .map_err(|e| e.message)?;
    let committed_object_hash = committed_state
        .objects
        .get(&object_id)
        .ok_or_else(|| "提交后缺少生成对象".to_string())?
        .content_hash
        .clone();

    // 3) variant 候选：修改对象（按 params.variant_scale 缩放，默认 1.15）并提交
    let variant_factor = params
        .get("variant_scale")
        .and_then(Value::as_f64)
        .unwrap_or(1.15) as f32;
    let variant_obj = scale_object(&obj, variant_factor);
    let variant_payload = serde_json::to_value(&variant_obj).map_err(|e| e.to_string())?;
    let cand_var = format!("cand-{generator_id}-variant");
    mgr.fork(&cand_var, None, "creator")
        .map_err(|e| e.message)?;
    mgr.edit_object(
        &cand_var,
        &object_id,
        variant_payload.clone(),
        Some(committed_object_hash.clone()),
        deps.clone(),
    )
    .map_err(|e| e.message)?;
    let commit2 = mgr.commit(&cand_var).map_err(|e| e.message)?;
    let variant_revision = commit2.revision.id.clone();
    let variant_object_hash = mgr
        .state_at(Some(&variant_revision))
        .map_err(|e| e.message)?
        .objects
        .get(&object_id)
        .map(|o| o.content_hash.clone())
        .unwrap_or_default();
    let variant_changed_vertices = variant_obj
        .vertices
        .iter()
        .zip(obj.vertices.iter())
        .filter(|(a, b)| (*a - *b).abs() > 1e-5)
        .count()
        / 3;
    let variant_doc = {
        let mut d = doc.clone();
        *d.get_object_mut(&object_id)? = variant_obj;
        d
    };

    // 4) 回退到已提交版本
    let rollback = mgr
        .rollback_to(&committed_revision, "creator")
        .map_err(|e| e.message)?;
    let rollback_revision = rollback.id.clone();
    let rolled_back_to = rollback.rolled_back_to.clone().unwrap_or_default();
    let rollback_state = mgr
        .state_at(Some(&rollback_revision))
        .map_err(|e| e.message)?;
    let rollback_entry = rollback_state.objects.get(&object_id).cloned();
    let object_present_after_rollback = rollback_entry.is_some();
    let rolled_back_object_hash = rollback_entry
        .as_ref()
        .map(|e| e.content_hash.clone())
        .unwrap_or_default();
    let rollback_state_equals_committed = rollback_state == committed_state;
    let rollback_doc = studio_validation::document_from_state(&rollback_state)
        .map_err(|e| format!("回退状态几何重建失败: {e}"))?;

    // 5) 非法候选：写入越界索引，几何校验拒绝并可追溯保留
    let invalid_candidate = format!("cand-{generator_id}-invalid");
    mgr.fork(&invalid_candidate, None, "creator")
        .map_err(|e| e.message)?;
    let mut bad_obj = obj.clone();
    if let Some(first) = bad_obj.indices.first_mut() {
        *first = 999_999;
    }
    let bad_payload = serde_json::to_value(&bad_obj).map_err(|e| e.to_string())?;
    let invalid_candidate_rejected;
    let invalid_candidate_error;
    let mut invalid_candidate_retained = false;
    // 如果 revision 层接受写入，则由几何校验拒绝后回退候选编辑（候选记录保留）。
    match mgr.edit_object(
        &invalid_candidate,
        &object_id,
        bad_payload,
        None,
        deps.clone(),
    ) {
        Ok(_) => {
            let mut view_state = mgr.state_at(None).map_err(|e| e.message)?;
            if let Some(stored) = view_state.objects.get_mut(&object_id) {
                stored.payload = serde_json::to_value(&bad_obj).unwrap();
            }
            match studio_validation::document_from_state(&view_state) {
                Err(e) => {
                    invalid_candidate_rejected = true;
                    invalid_candidate_error = Some(e);
                    let _ = mgr.rollback_candidate(&invalid_candidate);
                    invalid_candidate_retained = mgr
                        .load_store()
                        .map_err(|e| e.message)?
                        .candidates
                        .contains_key(&invalid_candidate);
                }
                Ok(_) => {
                    invalid_candidate_rejected = false;
                    invalid_candidate_error = Some("几何校验未按预期拒绝越界索引".into());
                }
            }
        }
        Err(e) => {
            invalid_candidate_rejected = true;
            invalid_candidate_error = Some(e.message);
            invalid_candidate_retained = mgr
                .load_store()
                .map_err(|e| e.message)?
                .candidates
                .contains_key(&invalid_candidate);
        }
    }

    // 6) 多视角无头渲染 + 修改前后图像 diff
    let cams = canonical_views(256, 256);
    let committed_doc = {
        let mut d = doc.clone();
        *d.get_object_mut(&object_id)? = obj.clone();
        d
    };
    let t0 = Instant::now();
    let mut renders_committed = Vec::new();
    let mut renders_rollback = Vec::new();
    for cam in &cams {
        let p1 = out_dir
            .join("renders")
            .join(format!("committed_{}.png", cam.name));
        let c = render_document_png(cam, &committed_doc, &p1)?;
        renders_committed.push(c);
    }
    let vb_path = out_dir.join("renders").join("variant_front.png");
    let variant_render = render_document_png(&cams[0], &variant_doc, &vb_path)?;
    for cam in &cams {
        let p2 = out_dir
            .join("renders")
            .join(format!("rollback_{}.png", cam.name));
        let r = render_document_png(cam, &rollback_doc, &p2)?;
        renders_rollback.push(r);
    }
    let software_render_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let render_diff = Some(diff_images(
        Path::new(&variant_render.path),
        Path::new(&renders_rollback[0].path),
        Some(&out_dir.join("renders").join("variant_vs_rollback_diff.png")),
    )?);

    let mut report = CreationPipelineReport {
        schema_version: 1,
        generator_id: generator_id.to_string(),
        generator_description: gen.description().to_string(),
        registered_generators: registry.list(),
        params: params.clone(),
        asset,
        geometry_path: geometry_path.to_string_lossy().to_string(),
        geometry_sha256,
        geometry_valid,
        geometry_validation_error: None,
        roundtrip_equal,
        base_revision,
        committed_revision,
        committed_object_hash,
        variant_revision,
        variant_object_hash,
        variant_changed_vertices,
        rollback_revision: rollback_revision.clone(),
        rolled_back_to,
        object_present_after_rollback,
        rolled_back_object_hash,
        rollback_state_equals_committed,
        invalid_candidate,
        invalid_candidate_rejected,
        invalid_candidate_error,
        invalid_candidate_retained,
        renders_committed,
        renders_rollback,
        render_diff,
        software_render_ms: (software_render_ms * 100.0).round() / 100.0,
        report_path: None,
    };
    let report_path = out_dir.join("creation-report.json");
    std::fs::write(
        &report_path,
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    report.report_path = Some(report_path.to_string_lossy().to_string());
    Ok(report)
}

/// 命令层摘要。
pub fn pipeline_summary(r: &CreationPipelineReport) -> Value {
    json!({
        "report_path": r.report_path, "generator_id": r.generator_id, "registered_generators": r.registered_generators,
        "asset": r.asset, "geometry_path": r.geometry_path, "geometry_sha256": r.geometry_sha256,
        "geometry_valid": r.geometry_valid, "roundtrip_equal": r.roundtrip_equal,
        "base_revision": r.base_revision, "committed_revision": r.committed_revision,
        "variant_revision": r.variant_revision, "variant_changed_vertices": r.variant_changed_vertices,
        "rollback_revision": r.rollback_revision, "rolled_back_to": r.rolled_back_to,
        "object_present_after_rollback": r.object_present_after_rollback,
        "rolled_back_object_hash": r.rolled_back_object_hash,
        "rollback_state_equals_committed": r.rollback_state_equals_committed,
        "committed_object_hash": r.committed_object_hash,
        "invalid_candidate": r.invalid_candidate, "invalid_candidate_rejected": r.invalid_candidate_rejected,
        "invalid_candidate_error": r.invalid_candidate_error, "invalid_candidate_retained": r.invalid_candidate_retained,
        "renders_committed": r.renders_committed, "renders_rollback": r.renders_rollback,
        "render_diff": r.render_diff, "software_render_ms": r.software_render_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TestPyramid {
        counter: Arc<AtomicUsize>,
    }
    impl CreatorGenerator for TestPyramid {
        fn id(&self) -> &str {
            "test-pyramid"
        }
        fn description(&self) -> &str {
            "测试用四棱锥生成器（验证注册 / 复用机制）"
        }
        fn generate(
            &self,
            params: &Value,
            doc: &mut GeometryDocument,
        ) -> GeneratorResult<GeneratedAsset> {
            self.counter.fetch_add(1, Ordering::SeqCst);
            let h = params.get("height").and_then(Value::as_f64).unwrap_or(0.5) as f32;
            ensure_material(
                doc,
                Material {
                    id: "mat:test".into(),
                    name: "Test".into(),
                    base_color: [0.6, 0.6, 0.9, 1.0],
                    metallic: 0.0,
                    roughness: 0.5,
                },
            )?;
            let mut mb = MeshBuilder::new();
            mb.add_cone([0.0, 0.0, 0.0], 0.3, h, 4);
            let obj = mb.finish("obj:test-pyramid", "TestPyramid", "mat:test");
            let vc = obj.vertices.len() / 3;
            let tc = obj.indices.len() / 3;
            doc.add_object(obj).map_err(|e| e.to_string())?;
            let (min, max) = bounds_of(doc);
            Ok(GeneratedAsset {
                generator_id: "test-pyramid".into(),
                object_ids: vec!["obj:test-pyramid".into()],
                material_ids: vec![],
                bone_ids: vec![],
                vertex_count: vc,
                triangle_count: tc,
                bounds_min: min,
                bounds_max: max,
            })
        }
    }

    fn tmp(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "studio-creators-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn registry_builtins_custom_registration_and_reuse() {
        let mut reg = default_registry().unwrap();
        let ids: Vec<String> = reg.list().into_iter().map(|g| g.id).collect();
        assert!(ids.contains(&"lantern".to_string()) && ids.contains(&"chair".to_string()));
        // 重复注册拒绝
        assert!(reg.register(Arc::new(LanternGenerator)).is_err());
        let counter = Arc::new(AtomicUsize::new(0));
        reg.register(Arc::new(TestPyramid {
            counter: counter.clone(),
        }))
        .unwrap();
        assert!(reg.get("test-pyramid").is_some());
        let (doc, asset) = reg
            .generate_document("test-pyramid", &json!({"height": 0.8}))
            .unwrap();
        assert_eq!(asset.generator_id, "test-pyramid");
        assert!(doc.validate().is_ok());
        assert_eq!(counter.load(Ordering::SeqCst), 1);
        // 复用：同一生成器多次生成到独立文档，结果一致
        let (d1, _) = reg
            .generate_document("lantern", &json!({"segments": 6}))
            .unwrap();
        let (d2, _) = reg
            .generate_document("lantern", &json!({"segments": 6}))
            .unwrap();
        assert_eq!(d1, d2);
        assert_ne!(d1.objects[0].vertices.len(), 0);
        assert!(reg.generate_document("missing", &json!({})).is_err());
        assert!(reg
            .generate_document("lantern", &json!({"segments": 2}))
            .is_err());
        assert!(reg
            .generate_document("chair", &json!({"scale": -1.0}))
            .is_err());
    }

    #[test]
    fn lantern_and_chair_geometry_validate_and_roundtrip() {
        let reg = default_registry().unwrap();
        let dir = tmp("geom");
        std::fs::create_dir_all(&dir).unwrap();
        for (id, name) in [("lantern", "obj:lantern"), ("chair", "obj:chair")] {
            let (doc, asset) = reg.generate_document(id, &json!({})).unwrap();
            assert!(doc.validate().is_ok());
            assert!(
                asset.vertex_count > 20 && asset.triangle_count > 20,
                "{asset:?}"
            );
            assert!(
                asset.bounds_min.iter().all(|v| v.is_finite())
                    && asset.bounds_max.iter().all(|v| v.is_finite())
            );
            assert!(asset
                .material_ids
                .iter()
                .all(|m| doc.materials.iter().any(|x| &x.id == m)));
            let p = dir.join(format!("{id}.geom.json"));
            doc.write_atomic(&p).unwrap();
            let load = GeometryDocument::read(&p).unwrap();
            assert_eq!(doc, load);
            assert!(load.get_object(name).is_ok());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn full_pipeline_generate_validate_candidate_rollback_render() {
        let reg = default_registry().unwrap();
        let dir = tmp("pipeline");
        let rep = run_creation_pipeline(
            &reg,
            "lantern",
            &json!({"segments": 6, "scale": 1.0, "variant_scale": 1.2}),
            &dir,
        )
        .unwrap();
        assert!(rep.geometry_valid, "{:?}", rep.geometry_validation_error);
        assert!(rep.roundtrip_equal);
        assert!(Path::new(&rep.geometry_path).is_file());
        assert_eq!(rep.registered_generators.len(), 2);
        assert_eq!(rep.asset.object_ids, vec!["obj:lantern".to_string()]);
        assert!(rep.base_revision != rep.committed_revision);
        assert!(rep.committed_revision != rep.variant_revision);
        assert_ne!(rep.committed_object_hash, rep.variant_object_hash);
        assert!(rep.variant_changed_vertices > 0);
        assert_eq!(rep.rolled_back_to, rep.committed_revision);
        assert_ne!(rep.rollback_revision, rep.variant_revision);
        assert!(rep.object_present_after_rollback);
        assert_eq!(rep.rolled_back_object_hash, rep.committed_object_hash);
        assert!(rep.rollback_state_equals_committed);
        // 非法候选被几何校验拒绝且候选记录保留
        assert!(
            rep.invalid_candidate_rejected,
            "{:?}",
            rep.invalid_candidate_error
        );
        assert!(
            rep.invalid_candidate_error
                .as_ref()
                .unwrap()
                .contains("越界"),
            "{:?}",
            rep.invalid_candidate_error
        );
        assert!(rep.invalid_candidate_retained);
        let store = RevisionManager::new(dir.join("revisions.json"))
            .load_store()
            .unwrap();
        assert!(store.candidates.contains_key("cand-lantern-invalid"));
        assert_eq!(store.current_revision, rep.rollback_revision);
        // 渲染多视角 + 回退后状态 + 修改前后图像差异
        assert_eq!(rep.renders_committed.len(), 3);
        assert_eq!(rep.renders_rollback.len(), 3);
        assert!(rep
            .renders_committed
            .iter()
            .all(|r| Path::new(&r.path).is_file() && r.pixels_covered > 500));
        let rd = rep.render_diff.as_ref().unwrap();
        assert!(!rd.identical && rd.changed_pixels > 0);
        assert!(Path::new(rd.diff_image_path.as_ref().unwrap()).is_file());
        // 报告落盘可重载
        let rp = rep.report_path.as_ref().unwrap();
        let loaded: CreationPipelineReport =
            serde_json::from_slice(&std::fs::read(rp).unwrap()).unwrap();
        assert_eq!(loaded.committed_revision, rep.committed_revision);
        assert_eq!(loaded.rollback_revision, rep.rollback_revision);
        assert!(loaded.software_render_ms >= 0.0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn chair_pipeline_is_generator_agnostic() {
        let reg = default_registry().unwrap();
        let dir = tmp("chair");
        let rep = run_creation_pipeline(
            &reg,
            "chair",
            &json!({"leg_height": 0.5, "variant_scale": 1.1}),
            &dir,
        )
        .unwrap();
        assert!(rep.geometry_valid && rep.roundtrip_equal);
        assert_eq!(rep.asset.object_ids, vec!["obj:chair".to_string()]);
        assert!(rep.rollback_state_equals_committed);
        assert_eq!(rep.renders_rollback.len(), 3);
        assert!(!rep.render_diff.as_ref().unwrap().identical);
        let _ = std::fs::remove_dir_all(dir);
    }
}
