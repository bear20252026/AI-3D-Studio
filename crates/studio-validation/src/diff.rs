//! 修改前后对比：PNG 图像差异、网格结构/顶点差异、碰撞报告变化。

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};
use studio_geometry::{GeometryDocument, GeometryObject};

use crate::mesh::SequenceCollisionReport;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageDiff {
    pub before: String,
    pub after: String,
    pub width: u32,
    pub height: u32,
    pub changed_pixels: u64,
    pub total_pixels: u64,
    pub changed_ratio: f32,
    pub mean_abs_diff: f32,
    pub max_channel_diff: u8,
    pub identical: bool,
    pub bounding_box: Option<[u32; 4]>,
    pub diff_image_path: Option<String>,
}

pub fn diff_images(
    before: &Path,
    after: &Path,
    diff_out: Option<&Path>,
) -> Result<ImageDiff, String> {
    let a = image::open(before)
        .map_err(|e| format!("open {}: {e}", before.display()))?
        .to_rgb8();
    let b = image::open(after)
        .map_err(|e| format!("open {}: {e}", after.display()))?
        .to_rgb8();
    if a.dimensions() != b.dimensions() {
        return Err(format!(
            "image dimension mismatch: {:?} vs {:?}",
            a.dimensions(),
            b.dimensions()
        ));
    }
    let (w, h) = a.dimensions();
    let mut out = image::RgbImage::new(w, h);
    let mut changed_pixels = 0u64;
    let mut sum_abs = 0u64;
    let mut max_diff = 0u8;
    let (mut minx, mut miny, mut maxx, mut maxy) = (u32::MAX, u32::MAX, 0u32, 0u32);
    for y in 0..h {
        for x in 0..w {
            let pa = a.get_pixel(x, y);
            let pb = b.get_pixel(x, y);
            let mut pixel_changed = false;
            for c in 0..3 {
                let d = pa[c].abs_diff(pb[c]);
                sum_abs += d as u64;
                max_diff = max_diff.max(d);
                if d > 0 {
                    pixel_changed = true;
                }
            }
            if pixel_changed {
                changed_pixels += 1;
                minx = minx.min(x);
                miny = miny.min(y);
                maxx = maxx.max(x);
                maxy = maxy.max(y);
                out.put_pixel(x, y, image::Rgb([255, 48, 48]));
            } else {
                // 背景差异显示为变暗的灰度底图，便于定位变化区域。
                let g = ((pa[0] as u16 + pa[1] as u16 + pa[2] as u16) / 6) as u8;
                out.put_pixel(x, y, image::Rgb([g, g, g]));
            }
        }
    }
    let mut diff_image_path = None;
    if let Some(p) = diff_out {
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        out.save(p)
            .map_err(|e| format!("save diff {}: {e}", p.display()))?;
        diff_image_path = Some(p.to_string_lossy().to_string());
    }
    let total = (w as u64) * (h as u64);
    Ok(ImageDiff {
        before: before.to_string_lossy().to_string(),
        after: after.to_string_lossy().to_string(),
        width: w,
        height: h,
        changed_pixels,
        total_pixels: total,
        changed_ratio: if total == 0 {
            0.0
        } else {
            changed_pixels as f32 / total as f32
        },
        mean_abs_diff: if total == 0 {
            0.0
        } else {
            sum_abs as f32 / (total * 3) as f32
        },
        max_channel_diff: max_diff,
        identical: changed_pixels == 0,
        bounding_box: (changed_pixels > 0).then_some([minx, miny, maxx, maxy]),
        diff_image_path,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MeshDiff {
    pub vertex_count_before: usize,
    pub vertex_count_after: usize,
    pub index_count_before: usize,
    pub index_count_after: usize,
    pub vertices_added: usize,
    pub vertices_removed: usize,
    pub vertices_moved: usize,
    pub max_vertex_displacement: f32,
    pub indices_changed: bool,
    pub topology_changed: bool,
    pub materials_changed: bool,
    pub skins_changed: bool,
    pub normals_changed: bool,
    pub uvs_changed: bool,
    pub objects_added: Vec<String>,
    pub objects_removed: Vec<String>,
    pub changed_objects: Vec<String>,
    pub identical: bool,
}

fn object_map(doc: &GeometryDocument) -> std::collections::BTreeMap<&str, &GeometryObject> {
    doc.objects.iter().map(|o| (o.id.as_str(), o)).collect()
}

/// 对比两份几何文档：顶点数/索引/位移/法线/UV/材质/蒙皮/对象增删。
pub fn diff_mesh(before: &GeometryDocument, after: &GeometryDocument) -> MeshDiff {
    let bm = object_map(before);
    let am = object_map(after);
    let objects_added: Vec<String> = am
        .keys()
        .filter(|k| !bm.contains_key(*k))
        .map(|k| k.to_string())
        .collect();
    let objects_removed: Vec<String> = bm
        .keys()
        .filter(|k| !am.contains_key(*k))
        .map(|k| k.to_string())
        .collect();
    let mut changed_objects = Vec::new();
    let mut vertex_count_before = 0usize;
    let mut vertex_count_after = 0usize;
    let mut index_count_before = 0usize;
    let mut index_count_after = 0usize;
    let mut vertices_added = 0usize;
    let mut vertices_removed = 0usize;
    let mut vertices_moved = 0usize;
    let mut max_disp = 0.0f32;
    let mut indices_changed = false;
    let mut skins_changed = false;
    let mut normals_changed = false;
    let mut uvs_changed = false;

    for (id, bo) in &bm {
        vertex_count_before += bo.vertices.len() / 3;
        index_count_before += bo.indices.len();
        let Some(ao) = am.get(id) else {
            vertices_removed += bo.vertices.len() / 3;
            continue;
        };
        let bv = bo.vertices.len() / 3;
        let av = ao.vertices.len() / 3;
        vertex_count_after += av;
        index_count_after += ao.indices.len();
        let common = bv.min(av);
        let mut moved = 0usize;
        for i in 0..common {
            let d = ((bo.vertices[i * 3] - ao.vertices[i * 3]).powi(2)
                + (bo.vertices[i * 3 + 1] - ao.vertices[i * 3 + 1]).powi(2)
                + (bo.vertices[i * 3 + 2] - ao.vertices[i * 3 + 2]).powi(2))
            .sqrt();
            if d > 1e-5 {
                moved += 1;
                max_disp = max_disp.max(d);
            }
        }
        let added = av.saturating_sub(bv);
        let removed = bv.saturating_sub(av);
        vertices_moved += moved;
        vertices_added += added;
        vertices_removed += removed;
        let idx_changed = bo.indices != ao.indices;
        let n_changed = bo.normals != ao.normals;
        let uv_changed = bo.uvs != ao.uvs;
        let s_changed = bo.skin != ao.skin;
        let mat_changed = bo.material != ao.material;
        indices_changed |= idx_changed;
        normals_changed |= n_changed;
        uvs_changed |= uv_changed;
        skins_changed |= s_changed;
        if moved > 0
            || added > 0
            || removed > 0
            || idx_changed
            || n_changed
            || uv_changed
            || s_changed
            || mat_changed
            || bo.kind != ao.kind
            || bo.name != ao.name
        {
            changed_objects.push(id.to_string());
        }
    }
    for (id, ao) in &am {
        if !bm.contains_key(id) {
            vertex_count_after += ao.vertices.len() / 3;
            index_count_after += ao.indices.len();
            vertices_added += ao.vertices.len() / 3;
            changed_objects.push(id.to_string());
        }
    }
    let materials_changed = before.materials.len() != after.materials.len()
        || before
            .materials
            .iter()
            .zip(after.materials.iter())
            .any(|(a, b)| {
                a.id != b.id
                    || a.name != b.name
                    || a.base_color != b.base_color
                    || (a.metallic - b.metallic).abs() > 1e-6
                    || (a.roughness - b.roughness).abs() > 1e-6
            });
    let topology_changed =
        indices_changed || !objects_added.is_empty() || !objects_removed.is_empty();
    let identical = vertices_moved == 0
        && vertices_added == 0
        && vertices_removed == 0
        && !topology_changed
        && !materials_changed
        && !skins_changed
        && !normals_changed
        && !uvs_changed
        && changed_objects.is_empty();
    MeshDiff {
        vertex_count_before,
        vertex_count_after,
        index_count_before,
        index_count_after,
        vertices_added,
        vertices_removed,
        vertices_moved,
        max_vertex_displacement: max_disp,
        indices_changed,
        topology_changed,
        materials_changed,
        skins_changed,
        normals_changed,
        uvs_changed,
        objects_added,
        objects_removed,
        changed_objects,
        identical,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollisionDelta {
    pub intersecting_triangles_peak_before: usize,
    pub intersecting_triangles_peak_after: usize,
    pub intersecting_triangles_peak_delta: i64,
    pub persistent_frames_max_before: usize,
    pub persistent_frames_max_after: usize,
    pub persistent_frames_max_delta: i64,
    pub affected_vertices_peak_before: usize,
    pub affected_vertices_peak_after: usize,
    pub affected_vertices_peak_delta: i64,
    pub max_penetration_depth_before: f32,
    pub max_penetration_depth_after: f32,
    pub max_penetration_depth_delta: f32,
    pub frames_with_intersection_before: usize,
    pub frames_with_intersection_after: usize,
    /// 修改后是否没有变差（三角数不增、持续帧不增、深度不增）。
    pub improved_or_equal: bool,
}

pub fn collision_delta(
    before: &SequenceCollisionReport,
    after: &SequenceCollisionReport,
) -> CollisionDelta {
    let itd = after.intersecting_triangles_peak as i64 - before.intersecting_triangles_peak as i64;
    let pfd = after.persistent_frames_max as i64 - before.persistent_frames_max as i64;
    let avd = after.affected_vertices_peak as i64 - before.affected_vertices_peak as i64;
    let dd = after.max_penetration_depth - before.max_penetration_depth;
    CollisionDelta {
        intersecting_triangles_peak_before: before.intersecting_triangles_peak,
        intersecting_triangles_peak_after: after.intersecting_triangles_peak,
        intersecting_triangles_peak_delta: itd,
        persistent_frames_max_before: before.persistent_frames_max,
        persistent_frames_max_after: after.persistent_frames_max,
        persistent_frames_max_delta: pfd,
        affected_vertices_peak_before: before.affected_vertices_peak,
        affected_vertices_peak_after: after.affected_vertices_peak,
        affected_vertices_peak_delta: avd,
        max_penetration_depth_before: before.max_penetration_depth,
        max_penetration_depth_after: after.max_penetration_depth,
        max_penetration_depth_delta: dd,
        frames_with_intersection_before: before.frames_with_intersection,
        frames_with_intersection_after: after.frames_with_intersection,
        improved_or_equal: itd <= 0 && pfd <= 0 && dd <= 1e-6,
    }
}

/// 便于测试/报告使用：按 id 收集对象集合。
pub fn object_ids(doc: &GeometryDocument) -> BTreeSet<String> {
    doc.objects.iter().map(|o| o.id.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{canonical_views, render_document_png};
    use studio_geometry::demo_character_document;

    #[test]
    fn image_and_mesh_diff_detect_changes_and_identity() {
        let dir = std::env::temp_dir().join(format!("studio-diff-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let cam = canonical_views(160, 120).into_iter().next().unwrap();
        let mut before = demo_character_document().unwrap();
        before
            .add_object(studio_geometry::make_sword_mesh("Sword"))
            .unwrap();
        before.get_object_mut("obj:weapon:sword").unwrap().material = None;
        let mut after = before.clone();
        for v in after.objects[0].vertices.as_chunks_mut::<3>().0 {
            v[0] += 0.3;
        }
        let pa = render_document_png(&cam, &before, &dir.join("a.png")).unwrap();
        let pb = render_document_png(&cam, &after, &dir.join("b.png")).unwrap();
        let img = diff_images(
            Path::new(&pa.path),
            Path::new(&pb.path),
            Some(&dir.join("diff.png")),
        )
        .unwrap();
        assert!(!img.identical);
        assert!(img.changed_pixels > 0);
        assert!(img.bounding_box.is_some());
        assert!(Path::new(img.diff_image_path.as_ref().unwrap()).is_file());
        let same = diff_images(Path::new(&pa.path), Path::new(&pa.path), None).unwrap();
        assert!(same.identical);

        let md = diff_mesh(&before, &after);
        assert!(!md.identical);
        assert!(md.vertices_moved > 0);
        assert!(md.max_vertex_displacement > 0.2);
        assert!(md.changed_objects.contains(&before.objects[0].id));
        let id = diff_mesh(&before, &before.clone());
        assert!(id.identical);
        let _ = std::fs::remove_dir_all(dir);
    }
}
