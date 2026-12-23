//! 网格几何检测：三角形相交、顶点穿透、受影响顶点、持续帧与最差帧。
//!
//! 检测对象为 `studio-geometry` 的三角网格（顶点 / 索引）。穿透深度为确定性代理量：
//! 相交三角形对的穿越平面深度（两侧顶点的平面距离取较小正值）；
//! 落入另一闭合网格内部的顶点到该网格表面的最近距离取最大；
//! 两者取最大并写入报告；该值用于前后对照与阈值判断，不等价于物理引擎接触求解器输出。

use std::path::Path;

use serde::{Deserialize, Serialize};

use studio_geometry::{GeometryDocument, GeometryObject};

const EPS: f32 = 1e-5;
/// 三角形 AABB 剪枝容差（不小于几何求交 EPS，保证不丢失接触对）。
const EPS_AABB: f32 = 1e-4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameScene {
    /// 动作名（原始动作 / 保留动作 / 压力动作）。
    pub action: String,
    /// 动作内帧号。
    pub frame_index: u32,
    /// 该帧中参与检测的网格对象（可带位移 / 变形后的顶点）。
    pub objects: Vec<GeometryObject>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CollisionHit {
    pub object_a: String,
    pub object_b: String,
    pub triangle_pairs: usize,
    /// 双方去重后的相交三角形数量（含顶点落入另一网格内部的三角形）。
    pub intersecting_triangles: usize,
    pub affected_vertices_a: Vec<usize>,
    pub affected_vertices_b: Vec<usize>,
    pub max_penetration_depth: f32,
}

impl CollisionHit {
    pub fn is_empty(&self) -> bool {
        self.triangle_pairs == 0
            && self.affected_vertices_a.is_empty()
            && self.affected_vertices_b.is_empty()
    }
    pub fn total_affected_vertices(&self) -> usize {
        self.affected_vertices_a.len() + self.affected_vertices_b.len()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionResult {
    pub hits: Vec<CollisionHit>,
    pub intersecting_triangles: usize,
    pub affected_vertices: usize,
    pub max_penetration_depth: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameCollision {
    pub frame_index: u32,
    pub action: String,
    pub hit_count: usize,
    pub intersecting_triangles: usize,
    pub affected_vertices: usize,
    pub max_penetration_depth: f32,
    pub hits: Vec<CollisionHit>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SequenceCollisionReport {
    pub pairs_checked: Vec<[String; 2]>,
    pub frames_checked: usize,
    pub frames_with_intersection: usize,
    /// 连续出现相交的最大帧数（持续帧）。
    pub persistent_frames_max: usize,
    /// 达到最大持续长度的帧区间（帧号闭区间）。
    pub persistent_frame_ranges: Vec<[u32; 2]>,
    pub intersecting_triangles_peak: usize,
    pub affected_vertices_peak: usize,
    pub affected_vertex_ids_peak: Vec<String>,
    pub max_penetration_depth: f32,
    pub worst_frame_index: Option<u32>,
    pub worst_frame_action: Option<String>,
    pub worst_frame_path: Option<String>,
    pub worst_frame_sha256: Option<String>,
    pub frames: Vec<FrameCollision>,
}

pub fn translate_object(obj: &GeometryObject, delta: [f32; 3]) -> GeometryObject {
    let mut out = obj.clone();
    translate_object_in_place(&mut out, delta);
    out
}

/// 原地平移对象顶点（避免为每次接触推出克隆整份网格 / 蒙皮数据）。
pub fn translate_object_in_place(obj: &mut GeometryObject, delta: [f32; 3]) {
    for v in obj.vertices.as_chunks_mut::<3>().0 {
        v[0] += delta[0];
        v[1] += delta[1];
        v[2] += delta[2];
    }
}

pub fn object_triangles(obj: &GeometryObject) -> Vec<[[f32; 3]; 3]> {
    let mut out = Vec::with_capacity(obj.indices.len() / 3);
    for tri in obj.indices.as_chunks::<3>().0 {
        let p = |i: u32| {
            let i = i as usize * 3;
            [obj.vertices[i], obj.vertices[i + 1], obj.vertices[i + 2]]
        };
        out.push([p(tri[0]), p(tri[1]), p(tri[2])]);
    }
    out
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add_scaled(a: [f32; 3], d: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + d[0] * t, a[1] + d[1] * t, a[2] + d[2] * t]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn segment_triangle(p: [f32; 3], q: [f32; 3], tri: [[f32; 3]; 3]) -> bool {
    let dir = sub(q, p);
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let h = cross(dir, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-8 {
        return false;
    }
    let inv = 1.0 / det;
    let s = sub(p, tri[0]);
    let u = inv * dot(s, h);
    if u < -EPS || u > 1.0 + EPS {
        return false;
    }
    let qvec = cross(s, e1);
    let v = inv * dot(dir, qvec);
    if v < -EPS || u + v > 1.0 + EPS {
        return false;
    }
    let t = inv * dot(e2, qvec);
    (-EPS..=1.0 + EPS).contains(&t)
}

fn point_in_triangle(p: [f32; 3], tri: [[f32; 3]; 3]) -> bool {
    let n = cross(sub(tri[1], tri[0]), sub(tri[2], tri[0]));
    if len(n) < 1e-9 {
        return false;
    }
    let d = dot(sub(p, tri[0]), n);
    if d.abs() > (len(n) * 1e-4) {
        return false;
    }
    let c1 = dot(cross(sub(tri[1], tri[0]), sub(p, tri[0])), n);
    let c2 = dot(cross(sub(tri[2], tri[1]), sub(p, tri[1])), n);
    let c3 = dot(cross(sub(tri[0], tri[2]), sub(p, tri[2])), n);
    (c1 >= -EPS && c2 >= -EPS && c3 >= -EPS) || (c1 <= EPS && c2 <= EPS && c3 <= EPS)
}

/// 三角形 - 三角形相交：边与三角形相交，或共面时顶点落在另一三角形内。
pub fn triangles_intersect(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> bool {
    for i in 0..3 {
        if segment_triangle(a[i], a[(i + 1) % 3], b) {
            return true;
        }
        if segment_triangle(b[i], b[(i + 1) % 3], a) {
            return true;
        }
    }
    for p in a {
        if point_in_triangle(p, b) {
            return true;
        }
    }
    for p in b {
        if point_in_triangle(p, a) {
            return true;
        }
    }
    false
}

fn ray_triangle(origin: [f32; 3], dir: [f32; 3], tri: [[f32; 3]; 3]) -> Option<f32> {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let h = cross(dir, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(origin, tri[0]);
    let u = inv * dot(s, h);
    if u < -1e-6 || u > 1.0 + 1e-6 {
        return None;
    }
    let q = cross(s, e1);
    let v = inv * dot(dir, q);
    if v < -1e-6 || u + v > 1.0 + 1e-6 {
        return None;
    }
    let t = inv * dot(e2, q);
    (t > 1e-5).then_some(t)
}

fn point_in_mesh(p: [f32; 3], tris: &[TriMeta]) -> bool {
    let raw = [1.0f32, 0.371, 0.231];
    let l = len(raw);
    let dir = [raw[0] / l, raw[1] / l, raw[2] / l];
    let mut hits: Vec<f32> = tris
        .iter()
        .filter_map(|m| ray_triangle(p, dir, m.tri))
        .collect();
    hits.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut unique = 0usize;
    let mut last = f32::NEG_INFINITY;
    for t in hits {
        if (t - last).abs() > 1e-4 {
            unique += 1;
            last = t;
        }
    }
    unique % 2 == 1
}

/// 三角形 + 预计算 AABB（用于对象内 / 三角形间快速剪枝）。
#[derive(Clone, Copy)]
struct TriMeta {
    tri: [[f32; 3]; 3],
    min: [f32; 3],
    max: [f32; 3],
}

fn build_tri_meta(obj: &GeometryObject) -> Vec<TriMeta> {
    let mut out = Vec::with_capacity(obj.indices.len() / 3);
    for tri in obj.indices.as_chunks::<3>().0 {
        let p = |i: u32| {
            let i = i as usize * 3;
            [obj.vertices[i], obj.vertices[i + 1], obj.vertices[i + 2]]
        };
        let t = [p(tri[0]), p(tri[1]), p(tri[2])];
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for q in t {
            for k in 0..3 {
                min[k] = min[k].min(q[k]);
                max[k] = max[k].max(q[k]);
            }
        }
        out.push(TriMeta { tri: t, min, max });
    }
    out
}

fn tri_boxes_overlap(a: &TriMeta, b: &TriMeta) -> bool {
    (0..3).all(|k| a.min[k] <= b.max[k] + EPS_AABB && b.min[k] <= a.max[k] + EPS_AABB)
}

fn closest_point_on_triangle(p: [f32; 3], tri: [[f32; 3]; 3]) -> [f32; 3] {
    let a = tri[0];
    let b = tri[1];
    let c = tri[2];
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add_scaled(a, ab, d1 / (d1 - d3));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add_scaled(a, ac, d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add_scaled(b, sub(c, b), w);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    [
        a[0] + ab[0] * v + ac[0] * w,
        a[1] + ab[1] * v + ac[1] * w,
        a[2] + ab[2] * v + ac[2] * w,
    ]
}

fn point_triangle_distance(p: [f32; 3], tri: [[f32; 3]; 3]) -> f32 {
    len(sub(p, closest_point_on_triangle(p, tri)))
}

fn object_aabb(obj: &GeometryObject) -> ([f32; 3], [f32; 3]) {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for v in obj.vertices.as_chunks::<3>().0 {
        for k in 0..3 {
            min[k] = min[k].min(v[k]);
            max[k] = max[k].max(v[k]);
        }
    }
    (min, max)
}

fn aabb_overlap(a: ([f32; 3], [f32; 3]), b: ([f32; 3], [f32; 3])) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] + EPS && b.0[k] <= a.1[k] + EPS)
}

fn plane_cross_depth(a: [[f32; 3]; 3], b: [[f32; 3]; 3]) -> f32 {
    let n = cross(sub(b[1], b[0]), sub(b[2], b[0]));
    let nl = len(n);
    if nl < 1e-9 {
        return 0.0;
    }
    let nn = [n[0] / nl, n[1] / nl, n[2] / nl];
    let d0 = dot(sub(a[0], b[0]), nn);
    let d1 = dot(sub(a[1], b[0]), nn);
    let d2 = dot(sub(a[2], b[0]), nn);
    let pos = d0.max(d1).max(d2);
    let neg = (-d0).max(-d1).max(-d2);
    if pos > EPS && neg > EPS {
        pos.min(neg)
    } else {
        0.0
    }
}

/// 对一对网格对象做相交 / 穿透检测。重叠但无表面相交时用顶点落入判定（闭合体）。
///
/// 加速：预计算每个三角形 AABB；对两个网格整体 AABB 先拒绝；在最优扫掠轴上按区间
/// 排序维护活动三角形集合，仅对 AABB 重叠的三角形对做精确相交测试。
/// 剪枝只跳过 AABB 不相交的三角形对（不可能产生几何相交），输出的相交集合 / 计数 /
/// 深度 / 受影响顶点与朴素全对比较语义等价（见 `tri_acceleration_matches_bruteforce` 测试）。
pub fn detect_pair(
    object_a: &str,
    a: &GeometryObject,
    object_b: &str,
    b: &GeometryObject,
) -> CollisionHit {
    let mut hit = CollisionHit {
        object_a: object_a.to_string(),
        object_b: object_b.to_string(),
        ..Default::default()
    };
    if a.vertices.len() < 3 || b.vertices.len() < 3 || a.indices.is_empty() || b.indices.is_empty()
    {
        return hit;
    }
    // 先用原始顶点 AABB 拒绝（无需构建三角形元数据 / 分配集合），对远离对象对最快。
    let (a_min, a_max) = object_aabb(a);
    let (b_min, b_max) = object_aabb(b);
    if !aabb_overlap((a_min, a_max), (b_min, b_max)) {
        return hit;
    }
    let ta = build_tri_meta(a);
    let tb = build_tri_meta(b);
    if ta.is_empty() || tb.is_empty() {
        return hit;
    }

    // 选择扫掠轴：优先两网格在该轴上都展开（min 范围更大）的轴，减少候选三角形对。
    let mut axis = 0usize;
    let mut best = f32::NEG_INFINITY;
    for k in 0..3 {
        let ea = a_max[k] - a_min[k];
        let eb = b_max[k] - b_min[k];
        let score = ea.min(eb) * 2.0 + ea + eb;
        if score > best {
            best = score;
            axis = k;
        }
    }
    let mut order_a: Vec<usize> = (0..ta.len()).collect();
    order_a.sort_unstable_by(|&i, &j| ta[i].min[axis].total_cmp(&ta[j].min[axis]));
    let mut order_b: Vec<usize> = (0..tb.len()).collect();
    order_b.sort_unstable_by(|&i, &j| tb[i].min[axis].total_cmp(&tb[j].min[axis]));

    let mut tri_a = vec![false; ta.len()];
    let mut tri_b = vec![false; tb.len()];
    let mut active: Vec<usize> = Vec::new();
    let mut b_ptr = 0usize;
    for &ia in &order_a {
        let am = &ta[ia];
        while b_ptr < order_b.len() && tb[order_b[b_ptr]].min[axis] <= am.max[axis] + EPS_AABB {
            active.push(order_b[b_ptr]);
            b_ptr += 1;
        }
        active.retain(|&ib| tb[ib].max[axis] >= am.min[axis] - EPS_AABB);
        for &ib in &active {
            let bm = &tb[ib];
            if !tri_boxes_overlap(am, bm) {
                continue;
            }
            if triangles_intersect(am.tri, bm.tri) {
                hit.triangle_pairs += 1;
                tri_a[ia] = true;
                tri_b[ib] = true;
                let depth =
                    plane_cross_depth(am.tri, bm.tri).max(plane_cross_depth(bm.tri, am.tri));
                hit.max_penetration_depth = hit.max_penetration_depth.max(depth);
            }
        }
    }
    // 顶点落入另一网格内部（闭合体）也算穿透。
    for (i, v) in a.vertices.as_chunks::<3>().0.iter().enumerate() {
        let p = [v[0], v[1], v[2]];
        if point_in_mesh(p, &tb) {
            hit.affected_vertices_a.push(i);
            let d = tb
                .iter()
                .map(|m| point_triangle_distance(p, m.tri))
                .fold(f32::INFINITY, f32::min);
            if d.is_finite() {
                hit.max_penetration_depth = hit.max_penetration_depth.max(d);
            }
            for (ti, m) in ta.iter().enumerate() {
                if m.tri.iter().any(|q| {
                    (q[0] - p[0]).abs() < 1e-6
                        && (q[1] - p[1]).abs() < 1e-6
                        && (q[2] - p[2]).abs() < 1e-6
                }) {
                    tri_a[ti] = true;
                }
            }
        }
    }
    for (i, v) in b.vertices.as_chunks::<3>().0.iter().enumerate() {
        let p = [v[0], v[1], v[2]];
        if point_in_mesh(p, &ta) {
            hit.affected_vertices_b.push(i);
            let d = ta
                .iter()
                .map(|m| point_triangle_distance(p, m.tri))
                .fold(f32::INFINITY, f32::min);
            if d.is_finite() {
                hit.max_penetration_depth = hit.max_penetration_depth.max(d);
            }
            for (ti, m) in tb.iter().enumerate() {
                if m.tri.iter().any(|q| {
                    (q[0] - p[0]).abs() < 1e-6
                        && (q[1] - p[1]).abs() < 1e-6
                        && (q[2] - p[2]).abs() < 1e-6
                }) {
                    tri_b[ti] = true;
                }
            }
        }
    }
    // 三角形相交的顶点也并入受影响顶点。
    for (ia, &flag) in tri_a.iter().enumerate() {
        if !flag {
            continue;
        }
        for k in 0..3 {
            let vi = a.indices[ia * 3 + k] as usize;
            if !hit.affected_vertices_a.contains(&vi) {
                hit.affected_vertices_a.push(vi);
            }
        }
    }
    for (ib, &flag) in tri_b.iter().enumerate() {
        if !flag {
            continue;
        }
        for k in 0..3 {
            let vi = b.indices[ib * 3 + k] as usize;
            if !hit.affected_vertices_b.contains(&vi) {
                hit.affected_vertices_b.push(vi);
            }
        }
    }
    hit.affected_vertices_a.sort_unstable();
    hit.affected_vertices_a.dedup();
    hit.affected_vertices_b.sort_unstable();
    hit.affected_vertices_b.dedup();
    hit.intersecting_triangles =
        tri_a.iter().filter(|&&x| x).count() + tri_b.iter().filter(|&&x| x).count();
    if hit.intersecting_triangles == 0
        && hit.affected_vertices_a.is_empty()
        && hit.affected_vertices_b.is_empty()
    {
        hit.max_penetration_depth = 0.0;
    }
    hit
}

pub fn detect_scene(objects: &[GeometryObject], pairs: &[(String, String)]) -> CollisionResult {
    let mut hits = Vec::new();
    for (a_id, b_id) in pairs {
        let (Some(a), Some(b)) = (
            objects.iter().find(|o| &o.id == a_id),
            objects.iter().find(|o| &o.id == b_id),
        ) else {
            continue;
        };
        let h = detect_pair(a_id, a, b_id, b);
        if !h.is_empty() {
            hits.push(h);
        }
    }
    let intersecting_triangles = hits.iter().map(|h| h.intersecting_triangles).sum();
    let affected_vertices = hits.iter().map(|h| h.total_affected_vertices()).sum();
    let max_penetration_depth = hits
        .iter()
        .map(|h| h.max_penetration_depth)
        .fold(0.0, f32::max);
    CollisionResult {
        hits,
        intersecting_triangles,
        affected_vertices,
        max_penetration_depth,
    }
}

/// 跨帧评估：相交三角形、持续帧、穿透深度、受影响顶点、最差帧截图。
pub fn evaluate_sequence(
    frames: &[FrameScene],
    pairs: &[(String, String)],
    output_dir: Option<&Path>,
    camera: &crate::camera::CameraSpec,
) -> SequenceCollisionReport {
    let mut report = SequenceCollisionReport {
        pairs_checked: pairs.iter().map(|(a, b)| [a.clone(), b.clone()]).collect(),
        frames_checked: frames.len(),
        ..Default::default()
    };
    let mut worst_score: (usize, usize, f32, i32) = (0, 0, 0.0, -1);
    let mut worst_frame_pos: Option<usize> = None;
    let mut run_start: Option<u32> = None;
    let mut run_last: u32;

    for (idx, frame) in frames.iter().enumerate() {
        let result = detect_scene(&frame.objects, pairs);
        let has = !result.hits.is_empty();
        if has {
            report.frames_with_intersection += 1;
            if run_start.is_none() {
                run_start = Some(frame.frame_index);
            }
            run_last = frame.frame_index;
            #[allow(unused_assignments)]
            {
                let _ = run_last;
            }
            let len = (run_last - run_start.unwrap()) as usize + 1;
            if len > report.persistent_frames_max {
                report.persistent_frames_max = len;
                report.persistent_frame_ranges = vec![[run_start.unwrap(), run_last]];
            } else if len == report.persistent_frames_max {
                let range = [run_start.unwrap(), run_last];
                if !report.persistent_frame_ranges.contains(&range) {
                    report.persistent_frame_ranges.push(range);
                }
            }
        } else if let Some(start) = run_start.take() {
            let _ = start;
        }
        report.intersecting_triangles_peak = report
            .intersecting_triangles_peak
            .max(result.intersecting_triangles);
        report.affected_vertices_peak = report.affected_vertices_peak.max(result.affected_vertices);
        report.max_penetration_depth = report
            .max_penetration_depth
            .max(result.max_penetration_depth);
        if result.max_penetration_depth >= worst_score.2 {
            let mut ids = Vec::new();
            for h in &result.hits {
                for v in &h.affected_vertices_a {
                    ids.push(format!("{}#{}", h.object_a, v));
                }
                for v in &h.affected_vertices_b {
                    ids.push(format!("{}#{}", h.object_b, v));
                }
            }
            ids.sort();
            ids.dedup();
            if !ids.is_empty() {
                report.affected_vertex_ids_peak = ids;
            }
        }
        let score = (
            result.intersecting_triangles,
            result.affected_vertices,
            result.max_penetration_depth,
            idx as i32,
        );
        if score.0 >= worst_score.0
            && score.1 >= worst_score.1
            && score.2 >= worst_score.2
            && score.3 > worst_score.3
        {
            worst_score = score;
            worst_frame_pos = Some(idx);
        }
        report.frames.push(FrameCollision {
            frame_index: frame.frame_index,
            action: frame.action.clone(),
            hit_count: result.hits.len(),
            intersecting_triangles: result.intersecting_triangles,
            affected_vertices: result.affected_vertices,
            max_penetration_depth: result.max_penetration_depth,
            hits: result.hits,
        });
    }
    // 若从未有相交，也选择深度/受影响最大的帧（通常首帧）作为最差帧截图。
    if worst_frame_pos.is_none() && !frames.is_empty() {
        worst_frame_pos = Some(0);
    }
    if let (Some(pos), Some(dir)) = (worst_frame_pos, output_dir) {
        let frame = &frames[pos];
        report.worst_frame_index = Some(frame.frame_index);
        report.worst_frame_action = Some(frame.action.clone());
        let doc = GeometryDocument {
            schema_version: 1,
            objects: frame.objects.clone(),
            bones: vec![],
            materials: vec![],
        };
        if std::fs::create_dir_all(dir).is_ok() {
            let path = dir.join(format!("worst-frame-{:04}.png", frame.frame_index));
            if let Ok(out) = crate::camera::render_document_png(camera, &doc, &path) {
                report.worst_frame_path = Some(out.path);
                report.worst_frame_sha256 = Some(out.sha256);
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::canonical_views;
    use studio_geometry::demo_character_document;

    fn box_mesh(id: &str, center: [f32; 3], half: [f32; 3]) -> GeometryObject {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (z, cz) in [(-1.0f32, -half[2]), (1.0, half[2])] {
            for (y, cy) in [(-1.0f32, -half[1]), (1.0, half[1])] {
                for (x, cx) in [(-1.0f32, -half[0]), (1.0, half[0])] {
                    let _ = (z, y, x);
                    vertices.extend_from_slice(&[center[0] + cx, center[1] + cy, center[2] + cz]);
                }
            }
        }
        // 8 顶点盒子 12 三角形（顶点顺序：z,y,x 位）
        let faces = [
            [0u32, 1, 3, 0, 3, 2],
            [4, 6, 7, 4, 7, 5],
            [0, 4, 5, 0, 5, 1],
            [2, 3, 7, 2, 7, 6],
            [0, 2, 6, 0, 6, 4],
            [1, 5, 7, 1, 7, 3],
        ];
        for f in faces {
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
            material: None,
            skin: None,
        }
    }

    fn grid_mesh(id: &str, axis: u8, n: usize) -> GeometryObject {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let span = 2.0f32;
        let step = span / n as f32;
        for j in 0..=n {
            for i in 0..=n {
                let u = -1.0 + i as f32 * step;
                let v = -1.0 + j as f32 * step;
                match axis {
                    0 => vertices.extend_from_slice(&[u, v, 0.0]),
                    1 => vertices.extend_from_slice(&[0.0, v, u]),
                    _ => vertices.extend_from_slice(&[u, v, 5.0]),
                }
            }
        }
        let w = (n + 1) as u32;
        for j in 0..n as u32 {
            for i in 0..n as u32 {
                let a = j * w + i;
                let b = a + 1;
                let c = a + w;
                let d = c + 1;
                indices.extend_from_slice(&[a, b, d, a, d, c]);
            }
        }
        GeometryObject {
            id: id.into(),
            name: id.into(),
            kind: "mesh".into(),
            vertices,
            indices,
            normals: vec![],
            uvs: vec![],
            material: None,
            skin: None,
        }
    }

    fn brute_force_detect(
        object_a: &str,
        a: &GeometryObject,
        object_b: &str,
        b: &GeometryObject,
    ) -> CollisionHit {
        let ta = build_tri_meta(a);
        let tb = build_tri_meta(b);
        let mut hit = CollisionHit {
            object_a: object_a.into(),
            object_b: object_b.into(),
            ..Default::default()
        };
        let mut flag_a = vec![false; ta.len()];
        let mut flag_b = vec![false; tb.len()];
        for (ia, xa) in ta.iter().enumerate() {
            for (ib, xb) in tb.iter().enumerate() {
                if triangles_intersect(xa.tri, xb.tri) {
                    hit.triangle_pairs += 1;
                    flag_a[ia] = true;
                    flag_b[ib] = true;
                    hit.max_penetration_depth = hit.max_penetration_depth.max(
                        plane_cross_depth(xa.tri, xb.tri).max(plane_cross_depth(xb.tri, xa.tri)),
                    );
                }
            }
        }
        for (i, v) in a.vertices.as_chunks::<3>().0.iter().enumerate() {
            let p = [v[0], v[1], v[2]];
            if point_in_mesh(p, &tb) {
                hit.affected_vertices_a.push(i);
                let d = tb
                    .iter()
                    .map(|m| point_triangle_distance(p, m.tri))
                    .fold(f32::INFINITY, f32::min);
                if d.is_finite() {
                    hit.max_penetration_depth = hit.max_penetration_depth.max(d);
                }
                for (ti, m) in ta.iter().enumerate() {
                    if m.tri.iter().any(|q| {
                        (q[0] - p[0]).abs() < 1e-6
                            && (q[1] - p[1]).abs() < 1e-6
                            && (q[2] - p[2]).abs() < 1e-6
                    }) {
                        flag_a[ti] = true;
                    }
                }
            }
        }
        for (i, v) in b.vertices.as_chunks::<3>().0.iter().enumerate() {
            let p = [v[0], v[1], v[2]];
            if point_in_mesh(p, &ta) {
                hit.affected_vertices_b.push(i);
                let d = ta
                    .iter()
                    .map(|m| point_triangle_distance(p, m.tri))
                    .fold(f32::INFINITY, f32::min);
                if d.is_finite() {
                    hit.max_penetration_depth = hit.max_penetration_depth.max(d);
                }
                for (ti, m) in tb.iter().enumerate() {
                    if m.tri.iter().any(|q| {
                        (q[0] - p[0]).abs() < 1e-6
                            && (q[1] - p[1]).abs() < 1e-6
                            && (q[2] - p[2]).abs() < 1e-6
                    }) {
                        flag_b[ti] = true;
                    }
                }
            }
        }
        for (ia, &f) in flag_a.iter().enumerate() {
            if f {
                for k in 0..3 {
                    let vi = a.indices[ia * 3 + k] as usize;
                    if !hit.affected_vertices_a.contains(&vi) {
                        hit.affected_vertices_a.push(vi);
                    }
                }
            }
        }
        for (ib, &f) in flag_b.iter().enumerate() {
            if f {
                for k in 0..3 {
                    let vi = b.indices[ib * 3 + k] as usize;
                    if !hit.affected_vertices_b.contains(&vi) {
                        hit.affected_vertices_b.push(vi);
                    }
                }
            }
        }
        hit.affected_vertices_a.sort_unstable();
        hit.affected_vertices_a.dedup();
        hit.affected_vertices_b.sort_unstable();
        hit.affected_vertices_b.dedup();
        hit.intersecting_triangles =
            flag_a.iter().filter(|&&x| x).count() + flag_b.iter().filter(|&&x| x).count();
        if hit.intersecting_triangles == 0
            && hit.affected_vertices_a.is_empty()
            && hit.affected_vertices_b.is_empty()
        {
            hit.max_penetration_depth = 0.0;
        }
        hit
    }

    #[test]
    fn tri_acceleration_matches_bruteforce() {
        let a = grid_mesh("a", 0, 10);
        let b = grid_mesh("b", 1, 10);
        let c = grid_mesh("c", 2, 10);
        for (x, y) in [(&a, &b), (&a, &c)] {
            let got = detect_pair(&x.id, x, &y.id, y);
            let want = brute_force_detect(&x.id, x, &y.id, y);
            assert_eq!(got.triangle_pairs, want.triangle_pairs);
            assert_eq!(got.intersecting_triangles, want.intersecting_triangles);
            assert_eq!(got.affected_vertices_a, want.affected_vertices_a);
            assert_eq!(got.affected_vertices_b, want.affected_vertices_b);
            assert!((got.max_penetration_depth - want.max_penetration_depth).abs() < 1e-6);
        }
    }

    #[test]
    fn overlapping_boxes_hit_and_separated_boxes_do_not() {
        let a = box_mesh("a", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let b = box_mesh("b", [1.5, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let hit = detect_pair("a", &a, "b", &b);
        assert!(hit.triangle_pairs > 0, "{hit:?}");
        assert!(hit.intersecting_triangles > 0);
        assert!(
            hit.max_penetration_depth > 0.0,
            "depth={}",
            hit.max_penetration_depth
        );
        assert!(!hit.affected_vertices_a.is_empty());
        let c = box_mesh("c", [5.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let none = detect_pair("a", &a, "c", &c);
        assert!(none.is_empty());
    }

    #[test]
    fn fully_contained_mesh_is_detected_via_inside_vertices() {
        let outer = box_mesh("outer", [0.0, 0.0, 0.0], [2.0, 2.0, 2.0]);
        let inner = box_mesh("inner", [0.0, 0.0, 0.0], [0.3, 0.3, 0.3]);
        let hit = detect_pair("outer", &outer, "inner", &inner);
        assert!(!hit.is_empty());
        assert_eq!(hit.affected_vertices_b.len(), 8);
        assert!(hit.max_penetration_depth > 0.0);
    }

    #[test]
    fn sequence_reports_persistent_frames_worst_frame_and_png() {
        let body = box_mesh("body", [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        let cloth = box_mesh("cloth", [0.0, 0.0, 0.0], [0.4, 0.4, 0.4]);
        let frames: Vec<FrameScene> = (0..3)
            .map(|i| FrameScene {
                action: "walk".into(),
                frame_index: i,
                objects: vec![body.clone(), cloth.clone()],
            })
            .collect();
        let dir = std::env::temp_dir().join(format!(
            "studio-val-seq-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let cam = canonical_views(160, 120).into_iter().next().unwrap();
        let rep = evaluate_sequence(
            &frames,
            &[("body".into(), "cloth".into())],
            Some(&dir),
            &cam,
        );
        assert_eq!(rep.frames_checked, 3);
        assert_eq!(rep.frames_with_intersection, 3);
        assert_eq!(rep.persistent_frames_max, 3);
        assert_eq!(rep.persistent_frame_ranges, vec![[0, 2]]);
        assert!(rep.max_penetration_depth > 0.0);
        assert!(rep.affected_vertices_peak > 0);
        let png = rep.worst_frame_path.clone().unwrap();
        assert!(Path::new(&png).is_file());
        let _ = demo_character_document();
        let _ = std::fs::remove_dir_all(dir);
    }
}
