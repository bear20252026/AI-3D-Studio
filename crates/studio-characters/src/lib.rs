//! M5 游戏角色：ThreadFit 接触 / 动态骨骼 / 独立穿脱 / 十指动作 / 头发-翼-尾-多层衣物双向碰撞
//! 以及不同体型、未参与调参的动作下的穿透残留压力测试框架。
//!
//! 几何均为程序化生成的 `*.geom.json` 网格（盒体），检测复用 `studio-validation` 的
//! 三角形相交 / 内部顶点 / 持续帧 / 穿透深度 / 最差帧截图；真实人体资产与真机渲染留待后续。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::json;

use studio_geometry::{Bone, GeometryDocument, GeometryObject, Material, Skin};
use studio_validation::{
    evaluate_sequence, mesh::translate_object_in_place, FrameScene, SequenceCollisionReport,
};

pub const FINGERS: [&str; 5] = ["thumb", "index", "middle", "ring", "pinky"];
pub const HANDS: [&str; 2] = ["l", "r"];
pub const BODY_ID: &str = "obj:body";

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BodyType {
    Slim,
    Standard,
    Heavy,
}

impl BodyType {
    /// 体型宽度 / 厚度系数：不同体型共用同一套服装与动作，用于穿透残留对照。
    pub fn scale(&self) -> [f32; 3] {
        match self {
            BodyType::Slim => [0.80, 1.0, 0.80],
            BodyType::Standard => [1.0, 1.0, 1.0],
            BodyType::Heavy => [1.35, 1.0, 1.35],
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            BodyType::Slim => "slim",
            BodyType::Standard => "standard",
            BodyType::Heavy => "heavy",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GarmentSpec {
    pub id: String,
    pub name: String,
    /// hair / wing / tail / inner / outer
    pub kind: String,
    /// 独立穿脱槽位：hair / wings / tail / inner / outer。
    pub slot: String,
    /// 绑定 / 动态骨骼（头发、翼、尾为动态骨骼）。
    pub bone: String,
    pub center: [f32; 3],
    pub half: [f32; 3],
    pub material: String,
}

#[derive(Debug, Clone)]
pub struct CharacterBuild {
    pub body_type: BodyType,
    pub doc: GeometryDocument,
    pub catalog: Vec<GarmentSpec>,
    pub equipped: BTreeSet<String>,
    pub finger_bones: Vec<String>,
    pub finger_objects: Vec<String>,
}

fn box_mesh(
    id: &str,
    name: &str,
    center: [f32; 3],
    half: [f32; 3],
    material: Option<String>,
) -> GeometryObject {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [0.0, 0.0, 1.0],
            [
                [-1.0, -1.0, 1.0],
                [1.0, -1.0, 1.0],
                [1.0, 1.0, 1.0],
                [-1.0, 1.0, 1.0],
            ],
        ),
        (
            [0.0, 0.0, -1.0],
            [
                [1.0, -1.0, -1.0],
                [-1.0, -1.0, -1.0],
                [-1.0, 1.0, -1.0],
                [1.0, 1.0, -1.0],
            ],
        ),
        (
            [1.0, 0.0, 0.0],
            [
                [1.0, -1.0, 1.0],
                [1.0, -1.0, -1.0],
                [1.0, 1.0, -1.0],
                [1.0, 1.0, 1.0],
            ],
        ),
        (
            [-1.0, 0.0, 0.0],
            [
                [-1.0, -1.0, -1.0],
                [-1.0, -1.0, 1.0],
                [-1.0, 1.0, 1.0],
                [-1.0, 1.0, -1.0],
            ],
        ),
        (
            [0.0, 1.0, 0.0],
            [
                [-1.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 1.0, -1.0],
                [-1.0, 1.0, -1.0],
            ],
        ),
        (
            [0.0, -1.0, 0.0],
            [
                [-1.0, -1.0, -1.0],
                [1.0, -1.0, -1.0],
                [1.0, -1.0, 1.0],
                [-1.0, -1.0, 1.0],
            ],
        ),
    ];
    for (_n, corners) in faces {
        let base = (vertices.len() / 3) as u32;
        for c in corners {
            vertices.extend_from_slice(&[
                center[0] + c[0] * half[0],
                center[1] + c[1] * half[1],
                center[2] + c[2] * half[2],
            ]);
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    GeometryObject {
        id: id.into(),
        name: name.into(),
        kind: "mesh".into(),
        vertices,
        indices,
        normals: vec![],
        uvs: vec![],
        material,
        skin: None,
    }
}

fn bind_all(obj: &mut GeometryObject, bone: &str) {
    let n = obj.vertices.len() / 3;
    let mut m = BTreeMap::new();
    m.insert(bone.to_string(), vec![1.0f32; n]);
    obj.skin = Some(Skin { bone_weights: m });
}

/// 服装 / 头发 / 翼 / 尾目录（相对体型的程序化盒体网格）。
pub fn garment_catalog(body: BodyType) -> Vec<GarmentSpec> {
    let [w, _, _d] = body.scale();
    let front = 0.20 * w;
    let mut out = Vec::new();
    let mk = |id: &str,
              name: &str,
              kind: &str,
              slot: &str,
              bone: &str,
              center: [f32; 3],
              half: [f32; 3],
              material: &str| GarmentSpec {
        id: id.into(),
        name: name.into(),
        kind: kind.into(),
        slot: slot.into(),
        bone: bone.into(),
        center,
        half,
        material: material.into(),
    };
    out.push(mk(
        "obj:hair",
        "Hair",
        "hair",
        "hair",
        "bone:hair",
        [0.0, 2.25, 0.0],
        [0.20 * w, 0.15, 0.18 * w],
        "mat:hair",
    ));
    out.push(mk(
        "obj:wing_l",
        "WingLeft",
        "wing",
        "wings",
        "bone:wing_l",
        [-(0.40 * w + 0.25), 1.45, -0.12],
        [0.22, 0.30, 0.04],
        "mat:feather",
    ));
    out.push(mk(
        "obj:wing_r",
        "WingRight",
        "wing",
        "wings",
        "bone:wing_r",
        [(0.40 * w + 0.25), 1.45, -0.12],
        [0.22, 0.30, 0.04],
        "mat:feather",
    ));
    out.push(mk(
        "obj:tail",
        "Tail",
        "tail",
        "tail",
        "bone:tail",
        [0.0, 0.75, -(0.20 * w + 0.16)],
        [0.08, 0.32, 0.04],
        "mat:hair",
    ));
    out.push(mk(
        "obj:inner_shirt",
        "InnerShirt",
        "inner",
        "inner",
        "bone:chest",
        [0.0, 1.15, front + 0.05],
        [0.30 * w, 0.42, 0.03],
        "mat:cloth",
    ));
    out.push(mk(
        "obj:outer_coat",
        "OuterCoat",
        "outer",
        "outer",
        "bone:coat",
        [0.0, 1.00, front + 0.14],
        [0.34 * w, 0.62, 0.03],
        "mat:cloth",
    ));
    out
}

/// 构建程序化角色：身体、十指骨骼/网格（左右手 × 五指）、动态骨骼（头发/双翼/尾）与服装目录。
pub fn build_character(body: BodyType) -> Result<CharacterBuild, String> {
    let [w, _, d] = body.scale();
    let mut doc = GeometryDocument::new();
    for (id, name, color) in [
        ("mat:skin", "Skin", [0.86, 0.68, 0.56, 1.0]),
        ("mat:hair", "Hair", [0.22, 0.17, 0.14, 1.0]),
        ("mat:feather", "Feather", [0.82, 0.84, 0.90, 1.0]),
        ("mat:cloth", "Cloth", [0.22, 0.36, 0.62, 1.0]),
    ] {
        doc.add_material(Material {
            id: id.into(),
            name: name.into(),
            base_color: color,
            metallic: 0.05,
            roughness: 0.8,
        })?;
    }
    let mk_bone =
        |id: &str, name: &str, parent: Option<&str>, head: [f32; 3], tail: [f32; 3]| Bone {
            id: id.into(),
            name: name.into(),
            parent: parent.map(|s| s.to_string()),
            head,
            tail,
        };
    doc.add_bone(mk_bone(
        "bone:spine",
        "spine",
        None,
        [0.0, 0.9, 0.0],
        [0.0, 1.55, 0.0],
    ))?;
    doc.add_bone(mk_bone(
        "bone:chest",
        "chest",
        Some("bone:spine"),
        [0.0, 1.15, 0.0],
        [0.0, 1.55, 0.0],
    ))?;
    doc.add_bone(mk_bone(
        "bone:head",
        "head",
        Some("bone:spine"),
        [0.0, 1.9, 0.0],
        [0.0, 2.1, 0.0],
    ))?;
    doc.add_bone(mk_bone(
        "bone:hair",
        "hair_dynamic",
        Some("bone:head"),
        [0.0, 2.1, 0.0],
        [0.0, 2.4, 0.0],
    ))?;
    doc.add_bone(mk_bone(
        "bone:wing_l",
        "wing_l_dynamic",
        Some("bone:spine"),
        [-(0.4 * w + 0.05), 1.45, -0.12],
        [-(0.4 * w + 0.5), 1.45, -0.12],
    ))?;
    doc.add_bone(mk_bone(
        "bone:wing_r",
        "wing_r_dynamic",
        Some("bone:spine"),
        [(0.4 * w + 0.05), 1.45, -0.12],
        [(0.4 * w + 0.5), 1.45, -0.12],
    ))?;
    doc.add_bone(mk_bone(
        "bone:tail",
        "tail_dynamic",
        Some("bone:spine"),
        [0.0, 1.0, -(0.2 * w)],
        [0.0, 0.5, -(0.2 * w + 0.3)],
    ))?;
    doc.add_bone(mk_bone(
        "bone:coat",
        "coat_cloth",
        Some("bone:spine"),
        [0.0, 1.0, 0.2 * w],
        [0.0, 0.4, 0.2 * w],
    ))?;
    doc.add_bone(mk_bone(
        "bone:hand_l",
        "hand_l",
        Some("bone:spine"),
        [-(0.35 * w + 0.1), 1.0, 0.0],
        [-(0.35 * w + 0.1), 0.85, 0.0],
    ))?;
    doc.add_bone(mk_bone(
        "bone:hand_r",
        "hand_r",
        Some("bone:spine"),
        [(0.35 * w + 0.1), 1.0, 0.0],
        [(0.35 * w + 0.1), 0.85, 0.0],
    ))?;

    let mut body_obj = box_mesh(
        BODY_ID,
        "Body",
        [0.0, 1.0, 0.0],
        [0.35 * w, 1.0, 0.20 * d],
        Some("mat:skin".into()),
    );
    bind_all(&mut body_obj, "bone:spine");
    doc.add_object(body_obj)?;

    let mut finger_bones = Vec::new();
    let mut finger_objects = Vec::new();
    for hand in HANDS {
        let sign = if hand == "r" { 1.0f32 } else { -1.0f32 };
        let hand_x = sign * (0.35 * w + 0.10);
        let hand_bone = format!("bone:hand_{hand}");
        for (i, finger) in FINGERS.iter().enumerate() {
            let bone_id = format!("bone:hand_{hand}:finger_{finger}");
            let z = -0.08 + i as f32 * 0.04;
            let head = [hand_x, 0.95, z];
            let tail = [hand_x, 0.80, z];
            doc.add_bone(mk_bone(
                &bone_id,
                &format!("finger_{hand}_{finger}"),
                Some(&hand_bone),
                head,
                tail,
            ))?;
            let obj_id = format!("obj:hand_{hand}:finger_{finger}");
            let mut f = box_mesh(
                &obj_id,
                &format!("Finger_{hand}_{finger}"),
                [hand_x, 0.875, z],
                [0.018, 0.06, 0.016],
                Some("mat:skin".into()),
            );
            bind_all(&mut f, &bone_id);
            doc.add_object(f)?;
            finger_bones.push(bone_id);
            finger_objects.push(obj_id);
        }
    }
    doc.validate()?;
    Ok(CharacterBuild {
        body_type: body,
        doc,
        catalog: garment_catalog(body),
        equipped: BTreeSet::new(),
        finger_bones,
        finger_objects,
    })
}

impl CharacterBuild {
    pub fn spec(&self, id: &str) -> Result<&GarmentSpec, String> {
        self.catalog
            .iter()
            .find(|g| g.id == id)
            .ok_or_else(|| format!("服装 / 附件不存在: {id}"))
    }
    pub fn garment_object(&self, spec: &GarmentSpec) -> GeometryObject {
        let mut o = box_mesh(
            &spec.id,
            &spec.name,
            spec.center,
            spec.half,
            Some(spec.material.clone()),
        );
        bind_all(&mut o, &spec.bone);
        o
    }
    /// 独立穿戴：仅把该件加入已装备集合，不影响其它槽位 / 部件。
    pub fn equip(&mut self, id: &str) -> Result<(), String> {
        let _ = self.spec(id)?.clone();
        self.equipped.insert(id.to_string());
        Ok(())
    }
    /// 独立脱下：仅移除该件；返回此前是否已装备。
    pub fn unequip(&mut self, id: &str) -> Result<bool, String> {
        let _ = self.spec(id)?;
        Ok(self.equipped.remove(id))
    }
    pub fn equip_all(&mut self) {
        for g in &self.catalog {
            self.equipped.insert(g.id.clone());
        }
    }
    pub fn equipped_specs(&self) -> Result<Vec<GarmentSpec>, String> {
        Ok(self
            .catalog
            .iter()
            .filter(|g| self.equipped.contains(&g.id))
            .cloned()
            .collect())
    }
    /// 基础对象 + 当前已装备件（其余件不在场景内）。
    pub fn objects(&self) -> Result<Vec<GeometryObject>, String> {
        let mut objs = self.doc.objects.clone();
        for spec in self.equipped_specs()? {
            objs.push(self.garment_object(&spec));
        }
        Ok(objs)
    }
    /// 当前应参与碰撞检测的对象对：身体 × 各件 + 各件之间（含多层衣物、翼/尾/头发相互）。
    pub fn pairs(&self) -> Result<Vec<(String, String)>, String> {
        let specs = self.equipped_specs()?;
        let mut pairs = Vec::new();
        for g in &specs {
            pairs.push((BODY_ID.to_string(), g.id.clone()));
        }
        for i in 0..specs.len() {
            for j in (i + 1)..specs.len() {
                pairs.push((specs[i].id.clone(), specs[j].id.clone()));
            }
        }
        Ok(pairs)
    }
}

/// ThreadFit 接触求解参数（仅在调参动作上选择）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ThreadFitTuning {
    /// 分离后保留的安全间隙。
    pub margin: f32,
    /// 最大接触迭代次数。
    pub iterations: u32,
    /// 每次迭代按 (穿透深度 + margin) 的推进比例。
    pub push_fraction: f32,
}

/// 动态骨骼 / 动作驱动：bone 的末端在动作末帧相对首帧的位移。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoneMotion {
    pub bone: String,
    pub offset: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterAction {
    pub name: String,
    pub frames: u32,
    #[serde(default)]
    pub motions: Vec<BoneMotion>,
    /// 是否属于未用于调参的保留动作（报告中区分）。
    #[serde(default)]
    pub held_out: bool,
}

fn object_bound_bones(obj: &GeometryObject) -> Vec<String> {
    obj.skin
        .as_ref()
        .map(|s| s.bone_weights.keys().cloned().collect())
        .unwrap_or_default()
}

fn aabb_center(obj: &GeometryObject) -> [f32; 3] {
    let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for v in obj.vertices.as_chunks::<3>().0 {
        for k in 0..3 {
            min[k] = min[k].min(v[k]);
            max[k] = max[k].max(v[k]);
        }
    }
    [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ]
}

fn apply_frame_motions(
    base: &[GeometryObject],
    body_type: BodyType,
    build: &CharacterBuild,
    action: &CharacterAction,
    t: f32,
) -> Vec<GeometryObject> {
    let mut objs: Vec<GeometryObject> = base.to_vec();
    let mut bone_offsets: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    // 动态骨骼附加静止姿态摆动：头发 / 翼 / 尾随动作相位有微小确定性摆动（保证全有限值）。
    let phase = (t * std::f32::consts::PI).sin();
    let [w, _, _d] = body_type.scale();
    bone_offsets.insert("bone:hair".into(), [0.0, -0.01 * phase, -0.01 * phase]);
    bone_offsets.insert("bone:wing_l".into(), [-0.02 * phase, 0.015 * phase, 0.0]);
    bone_offsets.insert("bone:wing_r".into(), [0.02 * phase, 0.015 * phase, 0.0]);
    bone_offsets.insert("bone:tail".into(), [0.03 * phase, 0.0, -0.02 * phase]);
    let _ = (w, build);
    for m in &action.motions {
        let e = bone_offsets.entry(m.bone.clone()).or_insert([0.0; 3]);
        for k in 0..3 {
            e[k] += m.offset[k] * t;
        }
    }
    for o in objs.iter_mut() {
        let deps = object_bound_bones(o);
        let mut delta = [0.0f32; 3];
        let mut moved = false;
        for b in &deps {
            if let Some(d) = bone_offsets.get(b) {
                for k in 0..3 {
                    delta[k] += d[k];
                }
                moved = true;
            }
        }
        if moved {
            for v in o.vertices.as_chunks_mut::<3>().0 {
                for k in 0..3 {
                    v[k] += delta[k];
                }
            }
        }
    }
    objs
}

fn norm_dir(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

/// 单帧 ThreadFit 接触投影：对每个 (a,b) 对检测穿透，把服装 / 附件沿远离对方质心方向推出；
/// 两件服装之间双向分摊（各自反向推开），身体与服装之间只推服装。
/// 返回本轮收敛前累计处理的接触次数。
pub fn solve_contacts(
    objects: &mut [GeometryObject],
    pairs: &[(String, String)],
    tuning: &ThreadFitTuning,
) -> usize {
    let mut contacts = 0usize;
    for _ in 0..tuning.iterations.max(1) {
        let mut any = false;
        for (a_id, b_id) in pairs {
            let (Some(ia), Some(ib)) = (
                objects.iter().position(|o| &o.id == a_id),
                objects.iter().position(|o| &o.id == b_id),
            ) else {
                continue;
            };
            let hit = studio_validation::detect_pair(a_id, &objects[ia], b_id, &objects[ib]);
            if hit.is_empty() {
                continue;
            }
            any = true;
            contacts += 1;
            let depth = hit.max_penetration_depth.max(0.005);
            let push = depth + tuning.margin;
            let dir = norm_dir({
                let ca = aabb_center(&objects[ia]);
                let cb = aabb_center(&objects[ib]);
                [cb[0] - ca[0], cb[1] - ca[1], cb[2] - ca[2]]
            });
            let a_garment = a_id.starts_with("obj:");
            let b_garment = b_id.starts_with("obj:");
            if a_garment && b_garment {
                let half = push * tuning.push_fraction * 0.5;
                translate_object_in_place(
                    &mut objects[ia],
                    [-dir[0] * half, -dir[1] * half, -dir[2] * half],
                );
                translate_object_in_place(
                    &mut objects[ib],
                    [dir[0] * half, dir[1] * half, dir[2] * half],
                );
            } else if b_garment {
                let p = push * tuning.push_fraction;
                translate_object_in_place(&mut objects[ib], [dir[0] * p, dir[1] * p, dir[2] * p]);
            } else if a_garment {
                let p = push * tuning.push_fraction;
                translate_object_in_place(
                    &mut objects[ia],
                    [-dir[0] * p, -dir[1] * p, -dir[2] * p],
                );
            }
        }
        if !any {
            break;
        }
    }
    contacts
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionResidual {
    pub action: String,
    pub held_out: bool,
    pub frames: u32,
    pub raw: SequenceCollisionReport,
    pub solved: SequenceCollisionReport,
    pub solver_contact_steps: usize,
    /// 求解后残留：相交三角形 / 持续帧 / 深度 / 受影响顶点 / 最差帧。
    pub residual_intersecting_triangles: usize,
    pub residual_persistent_frames: usize,
    pub residual_max_penetration_depth: f32,
    pub residual_affected_vertices: usize,
    pub worst_frame_path: Option<String>,
}

fn run_variant(
    build: &CharacterBuild,
    action: &CharacterAction,
    tuning: &ThreadFitTuning,
    apply_solver: bool,
    output_dir: Option<&Path>,
    tag: &str,
) -> Result<(SequenceCollisionReport, usize), String> {
    let base = build.objects()?;
    let pairs = build.pairs()?;
    let n = action.frames.max(1);
    let mut frames = Vec::with_capacity(n as usize);
    let mut steps_total = 0usize;
    for fi in 0..n {
        let t = if n <= 1 {
            0.0
        } else {
            fi as f32 / (n - 1) as f32
        };
        let mut objs = apply_frame_motions(&base, build.body_type, build, action, t);
        if apply_solver {
            steps_total += solve_contacts(&mut objs, &pairs, tuning);
        }
        frames.push(FrameScene {
            action: action.name.clone(),
            frame_index: fi,
            objects: objs,
        });
    }
    let camera = studio_validation::canonical_views(192, 192)
        .into_iter()
        .next()
        .unwrap();
    let out_dir = output_dir.map(|d| d.join(format!("{tag}_{}", action.name)));
    let report = evaluate_sequence(&frames, &pairs, out_dir.as_deref(), &camera);
    Ok((report, steps_total))
}

/// 模拟一个角色动作：同时给出未求解（raw）与 ThreadFit 求解后的碰撞 / 穿透残留报告。
pub fn simulate_action(
    build: &CharacterBuild,
    action: &CharacterAction,
    tuning: &ThreadFitTuning,
    output_dir: Option<&Path>,
) -> Result<ActionResidual, String> {
    let (raw, _) = run_variant(build, action, tuning, false, None, "raw")?;
    let (solved, steps) = run_variant(build, action, tuning, true, output_dir, "solved")?;
    Ok(ActionResidual {
        action: action.name.clone(),
        held_out: action.held_out,
        frames: action.frames.max(1),
        raw,
        solved: solved.clone(),
        solver_contact_steps: steps,
        residual_intersecting_triangles: solved.intersecting_triangles_peak,
        residual_persistent_frames: solved.persistent_frames_max,
        residual_max_penetration_depth: solved.max_penetration_depth,
        residual_affected_vertices: solved.affected_vertices_peak,
        worst_frame_path: solved.worst_frame_path.clone(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FingerReport {
    pub finger_bones: usize,
    pub finger_objects: usize,
    pub action: String,
    pub frames: u32,
    pub moved_objects: Vec<String>,
    pub max_finger_displacement: f32,
    pub all_finite: bool,
    pub contacts_with_other_objects: usize,
}

/// 十指动作：十根手指骨骼各自驱动对应手指网格，检查全部移动、全有限值且无额外接触。
pub fn ten_finger_action(build: &CharacterBuild, frames: u32) -> FingerReport {
    let base = build.doc.objects.clone();
    let mut motions = Vec::new();
    for (i, bone) in build.finger_bones.iter().enumerate() {
        let finger_idx = i % FINGERS.len();
        let hand = if i < FINGERS.len() { -1.0f32 } else { 1.0 };
        // 每个手指独立卷曲量（按手指序号差异化），朝掌心方向 + 轻微向内。
        let curl = 0.03 + 0.004 * finger_idx as f32;
        motions.push(BoneMotion {
            bone: bone.clone(),
            offset: [
                hand * -0.015 - hand * curl * 0.4,
                -curl,
                0.02 + 0.003 * finger_idx as f32,
            ],
        });
    }
    let action = CharacterAction {
        name: "ten_finger_tap".into(),
        frames: frames.max(2),
        motions,
        held_out: true,
    };
    let mut initial: BTreeMap<String, [f32; 3]> = BTreeMap::new();
    for id in &build.finger_objects {
        if let Some(o) = base.iter().find(|o| &o.id == id) {
            initial.insert(id.clone(), aabb_center(o));
        }
    }
    let end = apply_frame_motions(&base, build.body_type, build, &action, 1.0);
    let mut moved_objects = Vec::new();
    let mut max_disp = 0.0f32;
    let mut all_finite = true;
    for id in &build.finger_objects {
        if let Some(o) = end.iter().find(|o| &o.id == id) {
            let c = aabb_center(o);
            let p = initial[id];
            let d = ((c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2) + (c[2] - p[2]).powi(2)).sqrt();
            if d > 1e-5 {
                moved_objects.push(id.clone());
            }
            max_disp = max_disp.max(d);
            if !o.vertices.iter().all(|v| v.is_finite()) {
                all_finite = false;
            }
        }
    }
    // 手指之间两两检测有无意外接触（应为 0）。
    let mut contacts = 0usize;
    for i in 0..build.finger_objects.len() {
        for j in (i + 1)..build.finger_objects.len() {
            let (Some(a), Some(b)) = (
                end.iter().find(|o| o.id == build.finger_objects[i]),
                end.iter().find(|o| o.id == build.finger_objects[j]),
            ) else {
                continue;
            };
            if !studio_validation::detect_pair(&a.id, a, &b.id, b).is_empty() {
                contacts += 1;
            }
        }
    }
    FingerReport {
        finger_bones: build.finger_bones.len(),
        finger_objects: build.finger_objects.len(),
        action: action.name,
        frames: action.frames,
        moved_objects,
        max_finger_displacement: max_disp,
        all_finite,
        contacts_with_other_objects: contacts,
    }
}

/// 标准动作库：调参动作（calibration）与未用于调参的保留动作（held-out）严格分开。
pub fn standard_actions() -> (Vec<CharacterAction>, Vec<CharacterAction>) {
    let calib = vec![
        CharacterAction {
            name: "walk".into(),
            frames: 6,
            held_out: false,
            motions: vec![
                BoneMotion {
                    bone: "bone:coat".into(),
                    offset: [0.0, -0.03, -0.14],
                },
                BoneMotion {
                    bone: "bone:tail".into(),
                    offset: [0.03, 0.0, 0.0],
                },
            ],
        },
        CharacterAction {
            name: "turn".into(),
            frames: 6,
            held_out: false,
            motions: vec![
                BoneMotion {
                    bone: "bone:chest".into(),
                    offset: [0.04, 0.0, -0.12],
                },
                BoneMotion {
                    bone: "bone:wing_l".into(),
                    offset: [0.14, 0.0, 0.04],
                },
                BoneMotion {
                    bone: "bone:wing_r".into(),
                    offset: [-0.14, 0.0, 0.04],
                },
            ],
        },
    ];
    let held = vec![
        CharacterAction {
            name: "jump".into(),
            frames: 8,
            held_out: true,
            motions: vec![
                BoneMotion {
                    bone: "bone:coat".into(),
                    offset: [0.0, -0.06, -0.17],
                },
                BoneMotion {
                    bone: "bone:chest".into(),
                    offset: [0.0, 0.0, -0.12],
                },
                BoneMotion {
                    bone: "bone:tail".into(),
                    offset: [0.0, 0.05, 0.15],
                },
            ],
        },
        CharacterAction {
            name: "spin".into(),
            frames: 8,
            held_out: true,
            motions: vec![
                BoneMotion {
                    bone: "bone:wing_l".into(),
                    offset: [0.16, 0.0, 0.06],
                },
                BoneMotion {
                    bone: "bone:wing_r".into(),
                    offset: [-0.16, 0.0, 0.06],
                },
                BoneMotion {
                    bone: "bone:coat".into(),
                    offset: [0.0, 0.0, -0.10],
                },
                BoneMotion {
                    bone: "bone:hair".into(),
                    offset: [0.0, -0.18, 0.0],
                },
            ],
        },
        CharacterAction {
            name: "sit".into(),
            frames: 8,
            held_out: true,
            motions: vec![
                BoneMotion {
                    bone: "bone:coat".into(),
                    offset: [0.0, -0.25, -0.17],
                },
                BoneMotion {
                    bone: "bone:chest".into(),
                    offset: [0.0, -0.10, -0.12],
                },
                BoneMotion {
                    bone: "bone:tail".into(),
                    offset: [0.0, -0.15, 0.15],
                },
            ],
        },
    ];
    (calib, held)
}

fn residual_score(actions: &[ActionResidual]) -> (usize, usize, f32) {
    let tris: usize = actions
        .iter()
        .map(|a| a.residual_intersecting_triangles)
        .sum();
    let persist: usize = actions.iter().map(|a| a.residual_persistent_frames).sum();
    let depth: f32 = actions
        .iter()
        .map(|a| a.residual_max_penetration_depth)
        .sum();
    (tris, persist, depth)
}

type TuneCandidate = (ThreadFitTuning, Vec<ActionResidual>, (usize, usize, f32));

/// 只在 calibration 动作上选择 ThreadFit 参数（最小 margin 优先、残留最小）。
pub fn tune_on_calibration(
    build: &CharacterBuild,
    calibration: &[CharacterAction],
) -> Result<(ThreadFitTuning, Vec<ActionResidual>), String> {
    let mut best: Option<TuneCandidate> = None;
    for margin in [0.0f32, 0.01, 0.02, 0.04, 0.08] {
        let tuning = ThreadFitTuning {
            margin,
            iterations: 6,
            push_fraction: 0.9,
        };
        let mut results = Vec::new();
        for a in calibration {
            results.push(simulate_action(build, a, &tuning, None)?);
        }
        let score = residual_score(&results);
        let better = match &best {
            None => true,
            Some((bt, _, bs)) => {
                (score.0, score.1) < (bs.0, bs.1)
                    || ((score.0, score.1) == (bs.0, bs.1)
                        && (score.2 < bs.2 - 1e-6
                            || ((score.2 - bs.2).abs() <= 1e-6 && tuning.margin < bt.margin)))
            }
        };
        if better {
            best = Some((tuning, results, score));
        }
    }
    let (t, r, _) = best.ok_or_else(|| "没有可用的 calibration 参数".to_string())?;
    Ok((t, r))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyTypeResidual {
    pub body_type: String,
    pub tuning: ThreadFitTuning,
    pub calibration: Vec<ActionResidual>,
    pub evaluation: Vec<ActionResidual>,
    pub max_residual_intersecting_triangles: usize,
    pub max_residual_persistent_frames: usize,
    pub max_residual_penetration_depth: f32,
    pub max_residual_affected_vertices: usize,
    pub worst_frame_path: Option<String>,
}

/// 穿透残留报告：不同体型 + 未用于调参的动作 + 多层服装（含头发/翼/尾）全装备。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterStressReport {
    pub schema_version: u32,
    pub output_dir: String,
    pub calibration_action_names: Vec<String>,
    pub held_out_action_names: Vec<String>,
    pub equipped: Vec<String>,
    pub body_type_results: Vec<BodyTypeResidual>,
    pub finger_report: FingerReport,
    pub report_path: Option<String>,
}

pub fn run_character_stress(output_dir: &Path) -> Result<CharacterStressReport, String> {
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let (calib, held) = standard_actions();
    let mut body_results = Vec::new();
    let mut finger_report = None;
    for body in [BodyType::Slim, BodyType::Standard, BodyType::Heavy] {
        let mut build = build_character(body)?;
        build.equip_all();
        if finger_report.is_none() {
            finger_report = Some(ten_finger_action(&build, 6));
        }
        let (tuning, cal_res) = tune_on_calibration(&build, &calib)?;
        let mut eval = Vec::new();
        let dir = output_dir.join(body.as_str());
        for a in &held {
            eval.push(simulate_action(&build, a, &tuning, Some(&dir))?);
        }
        let max_tris = eval
            .iter()
            .map(|a| a.residual_intersecting_triangles)
            .max()
            .unwrap_or(0);
        let max_persist = eval
            .iter()
            .map(|a| a.residual_persistent_frames)
            .max()
            .unwrap_or(0);
        let max_depth = eval
            .iter()
            .map(|a| a.residual_max_penetration_depth)
            .fold(0.0f32, f32::max);
        let max_aff = eval
            .iter()
            .map(|a| a.residual_affected_vertices)
            .max()
            .unwrap_or(0);
        let worst = eval
            .iter()
            .max_by(|a, b| {
                a.residual_intersecting_triangles
                    .cmp(&b.residual_intersecting_triangles)
                    .then(
                        a.residual_max_penetration_depth
                            .partial_cmp(&b.residual_max_penetration_depth)
                            .unwrap_or(std::cmp::Ordering::Equal),
                    )
            })
            .and_then(|a| a.worst_frame_path.clone());
        body_results.push(BodyTypeResidual {
            body_type: body.as_str().into(),
            tuning,
            calibration: cal_res,
            evaluation: eval,
            max_residual_intersecting_triangles: max_tris,
            max_residual_persistent_frames: max_persist,
            max_residual_penetration_depth: max_depth,
            max_residual_affected_vertices: max_aff,
            worst_frame_path: worst,
        });
    }
    let mut build = build_character(BodyType::Standard)?;
    build.equip_all();
    let report = CharacterStressReport {
        schema_version: 1,
        output_dir: output_dir.to_string_lossy().to_string(),
        calibration_action_names: calib.iter().map(|a| a.name.clone()).collect(),
        held_out_action_names: held.iter().map(|a| a.name.clone()).collect(),
        equipped: build.equipped.iter().cloned().collect(),
        body_type_results: body_results,
        finger_report: finger_report.unwrap_or_else(|| ten_finger_action(&build, 6)),
        report_path: None,
    };
    let path = output_dir.join("stress-report.json");
    std::fs::write(
        &path,
        serde_json::to_vec_pretty(&report).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut report = report;
    report.report_path = Some(path.to_string_lossy().to_string());
    Ok(report)
}

pub fn report_json_summary(report: &CharacterStressReport) -> serde_json::Value {
    json!({
        "report_path": report.report_path,
        "calibration_actions": report.calibration_action_names,
        "held_out_actions": report.held_out_action_names,
        "equipped": report.equipped,
        "body_types": report.body_type_results.iter().map(|b| json!({
            "body_type": b.body_type, "tuning": b.tuning,
            "max_residual_intersecting_triangles": b.max_residual_intersecting_triangles,
            "max_residual_persistent_frames": b.max_residual_persistent_frames,
            "max_residual_penetration_depth": b.max_residual_penetration_depth,
            "max_residual_affected_vertices": b.max_residual_affected_vertices,
            "worst_frame_path": b.worst_frame_path,
            "actions": b.evaluation.iter().map(|a| json!({
                "action": a.action, "held_out": a.held_out, "frames": a.frames,
                "raw_intersecting_triangles": a.raw.intersecting_triangles_peak,
                "residual_intersecting_triangles": a.residual_intersecting_triangles,
                "residual_persistent_frames": a.residual_persistent_frames,
                "residual_max_penetration_depth": a.residual_max_penetration_depth,
                "residual_affected_vertices": a.residual_affected_vertices,
                "worst_frame_path": a.worst_frame_path,
                "solver_contact_steps": a.solver_contact_steps,
            })).collect::<Vec<_>>()
        })).collect::<Vec<_>>(),
        "finger_report": report.finger_report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_validation::mesh::translate_object;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "studio-char-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn build_has_ten_fingers_and_catalog_items() {
        let b = build_character(BodyType::Standard).unwrap();
        assert_eq!(b.finger_bones.len(), 10);
        assert_eq!(b.finger_objects.len(), 10);
        assert_eq!(b.catalog.len(), 6);
        let kinds: BTreeSet<&str> = b.catalog.iter().map(|g| g.kind.as_str()).collect();
        for k in ["hair", "wing", "tail", "inner", "outer"] {
            assert!(kinds.contains(k), "missing {k}");
        }
        // 全装备时对象和属性全有限
        let mut b = b;
        b.equip_all();
        let objs = b.objects().unwrap();
        assert!(objs.len() >= 17);
        assert!(objs
            .iter()
            .all(|o| o.vertices.iter().all(|v| v.is_finite())));
        let fr = ten_finger_action(&b, 6);
        assert_eq!(fr.moved_objects.len(), 10, "{fr:?}");
        assert!(fr.all_finite);
        assert!(fr.max_finger_displacement > 0.0);
        assert_eq!(fr.contacts_with_other_objects, 0);
    }

    #[test]
    fn independent_equip_and_unequip() {
        let mut b = build_character(BodyType::Standard).unwrap();
        b.equip("obj:hair").unwrap();
        b.equip("obj:wing_l").unwrap();
        b.equip("obj:wing_r").unwrap();
        let ids: BTreeSet<String> = b
            .objects()
            .unwrap()
            .into_iter()
            .filter(|o| o.id.starts_with("obj:h") || o.id.starts_with("obj:w"))
            .map(|o| o.id)
            .collect();
        assert!(
            ids.contains("obj:hair") && ids.contains("obj:wing_l") && ids.contains("obj:wing_r")
        );
        assert!(b.unequip("obj:hair").unwrap());
        assert!(!b.equipped.contains("obj:hair"));
        assert!(b.equipped.contains("obj:wing_l") && b.equipped.contains("obj:wing_r"));
        let objs = b.objects().unwrap();
        assert!(!objs.iter().any(|o| o.id == "obj:hair"));
        assert!(objs.iter().any(|o| o.id == "obj:wing_l"));
        assert!(!b.unequip("obj:hair").unwrap());
        assert!(b.equip("obj:not_exist").is_err());
        // 同时脱下翼与尾互不影响
        b.equip("obj:tail").unwrap();
        b.unequip("obj:wing_l").unwrap();
        assert!(b.equipped.contains("obj:wing_r") && b.equipped.contains("obj:tail"));
    }

    #[test]
    fn bidirectional_collision_detection_is_order_independent() {
        let b = build_character(BodyType::Heavy).unwrap();
        let body = b.doc.objects.iter().find(|o| o.id == BODY_ID).unwrap();
        let coat_spec = b.spec("obj:outer_coat").unwrap();
        let coat = b.garment_object(coat_spec);
        let pushed = translate_object(&coat, [0.0, 0.0, -0.30]);
        let h1 = studio_validation::detect_pair(BODY_ID, body, "obj:outer_coat", &pushed);
        let h2 = studio_validation::detect_pair("obj:outer_coat", &pushed, BODY_ID, body);
        assert!(!h1.is_empty() && !h2.is_empty());
        assert_eq!(h1.triangle_pairs, h2.triangle_pairs);
        assert_eq!(h1.intersecting_triangles, h2.intersecting_triangles);
        assert!((h1.max_penetration_depth - h2.max_penetration_depth).abs() < 1e-6);
        // 多层：外衣与内衣互相遮挡也成对检测
        let mut bb = b.clone();
        bb.equip_all();
        let pairs = bb.pairs().unwrap();
        assert!(pairs.contains(&(BODY_ID.into(), "obj:outer_coat".into())));
        assert!(pairs.contains(&("obj:inner_shirt".into(), "obj:outer_coat".into())));
        assert!(pairs.contains(&("obj:wing_l".into(), "obj:tail".into())));
    }

    #[test]
    fn threadfit_solver_reduces_penetration_and_stress_report_is_reproducible() {
        let mut b = build_character(BodyType::Standard).unwrap();
        b.equip_all();
        let (calib, held) = standard_actions();
        // 确认保留动作与调参动作名称不相交
        for h in &held {
            assert!(!calib.iter().any(|c| c.name == h.name));
            assert!(h.held_out);
        }
        let tuning = ThreadFitTuning {
            margin: 0.02,
            iterations: 6,
            push_fraction: 0.9,
        };
        let dir = tmp("stress-std");
        let mut any_solved_zero = false;
        for a in calib.iter().chain(held.iter()) {
            let r = simulate_action(&b, a, &tuning, Some(&dir)).unwrap();
            assert!(
                r.raw.intersecting_triangles_peak > 0,
                "动作 {} 应触发穿透用于验证求解器",
                a.name
            );
            assert!(
                r.residual_intersecting_triangles <= r.raw.intersecting_triangles_peak,
                "求解后不应比原始更差: {}",
                a.name
            );
            assert!(
                r.residual_max_penetration_depth <= r.raw.max_penetration_depth + 1e-6,
                "{}",
                a.name
            );
            if r.residual_intersecting_triangles == 0 {
                any_solved_zero = true;
            }
            assert!(r
                .worst_frame_path
                .as_ref()
                .map(|p| Path::new(p).is_file())
                .unwrap_or(false));
        }
        assert!(any_solved_zero, "至少一个动作应被 ThreadFit 完全消除穿透");

        let out = tmp("stress-report");
        let rep = run_character_stress(&out).unwrap();
        assert_eq!(rep.body_type_results.len(), 3);
        assert_eq!(
            rep.body_type_results
                .iter()
                .map(|b| b.body_type.as_str())
                .collect::<Vec<_>>(),
            vec!["slim", "standard", "heavy"]
        );
        for b in &rep.body_type_results {
            assert_eq!(b.evaluation.len(), held.len());
            assert!(b.evaluation.iter().all(|a| a.held_out));
            assert!(b.evaluation.iter().all(|a| a
                .worst_frame_path
                .as_ref()
                .map(|p| Path::new(p).is_file())
                .unwrap_or(false)));
            assert!(b.calibration.iter().all(|a| !a.held_out));
        }
        // 不同体型穿透残留可区分（非全部相同）
        let heavies: Vec<(usize, f32)> = rep
            .body_type_results
            .iter()
            .map(|b| {
                (
                    b.max_residual_intersecting_triangles,
                    b.max_residual_penetration_depth,
                )
            })
            .collect();
        assert!(
            heavies.windows(2).any(|w| w[0] != w[1]),
            "不同体型残留应有差异: {heavies:?}"
        );
        let path = rep.report_path.clone().unwrap();
        assert!(Path::new(&path).is_file());
        let reloaded: CharacterStressReport =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(reloaded.body_type_results.len(), 3);
        assert_eq!(
            reloaded.calibration_action_names,
            rep.calibration_action_names
        );
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&out);
    }
}
