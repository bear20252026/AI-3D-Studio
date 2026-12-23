//! 原画机位对齐检查与多视角无头软件光栅渲染（PNG）。
//!
//! 渲染器为纯 Rust 软件光栅器（z-buffer + 兰伯特光照），用于 Linux 上可复现的
//! 反馈循环抓图与前后对比；不依赖 GPU/浏览器，不等价于原版 WebGL 外观。

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use studio_geometry::{GeometryDocument, GeometryObject, Material};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CameraSpec {
    pub name: String,
    /// 是否与原画参考机位对齐（由对齐检查设置）。
    #[serde(default)]
    pub aligned_with_art: bool,
    pub art_reference: String,
    pub position: [f32; 3],
    pub target: [f32; 3],
    pub up: [f32; 3],
    pub fov_y_deg: f32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraAlignment {
    pub aligned: bool,
    pub tolerance: f32,
    pub position_delta: f32,
    pub target_delta: f32,
    pub fov_delta: f32,
    pub reasons: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderOutput {
    pub view: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub sha256: String,
    pub triangles_total: usize,
    pub triangles_drawn: usize,
    pub pixels_covered: usize,
}

/// 原画机位：正/背/侧三视角，映射到角色常见的原画参考视角。
pub fn canonical_views(width: u32, height: u32) -> Vec<CameraSpec> {
    let w = width.max(16);
    let h = height.max(16);
    let dist = 4.0f32;
    vec![
        CameraSpec {
            name: "front".into(),
            aligned_with_art: true,
            art_reference: "art://character/front".into(),
            position: [0.0, 0.9, dist],
            target: [0.0, 0.9, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y_deg: 40.0,
            width: w,
            height: h,
        },
        CameraSpec {
            name: "back".into(),
            aligned_with_art: true,
            art_reference: "art://character/back".into(),
            position: [0.0, 0.9, -dist],
            target: [0.0, 0.9, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y_deg: 40.0,
            width: w,
            height: h,
        },
        CameraSpec {
            name: "side".into(),
            aligned_with_art: true,
            art_reference: "art://character/side".into(),
            position: [dist, 0.9, 0.0],
            target: [0.0, 0.9, 0.0],
            up: [0.0, 1.0, 0.0],
            fov_y_deg: 40.0,
            width: w,
            height: h,
        },
    ]
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// 比较候选机位与原画参考机位（位置 / 目标点 / 垂直视场角）。
pub fn align_camera(
    reference: &CameraSpec,
    candidate: &CameraSpec,
    tolerance: f32,
) -> CameraAlignment {
    let position_delta = dist3(reference.position, candidate.position);
    let target_delta = dist3(reference.target, candidate.target);
    let fov_delta = (reference.fov_y_deg - candidate.fov_y_deg).abs();
    let mut reasons = Vec::new();
    if position_delta.is_nan() || position_delta > tolerance {
        reasons.push(format!("position_delta {position_delta:.4} > {tolerance}"));
    }
    if target_delta.is_nan() || target_delta > tolerance {
        reasons.push(format!("target_delta {target_delta:.4} > {tolerance}"));
    }
    if fov_delta.is_nan() || fov_delta > 0.05 {
        reasons.push(format!("fov_delta {fov_delta:.4} > 0.05"));
    }
    if (reference.up[1] - candidate.up[1]).abs() > 1e-3
        || (reference.up[0] - candidate.up[0]).abs() > 1e-3
    {
        reasons.push("up vector differs".into());
    }
    CameraAlignment {
        aligned: reasons.is_empty(),
        tolerance,
        position_delta,
        target_delta,
        fov_delta,
        reasons,
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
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
fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l < 1e-9 {
        [0.0, 0.0, 0.0]
    } else {
        [a[0] / l, a[1] / l, a[2] / l]
    }
}

fn tint_for(id: &str) -> [f32; 3] {
    let mut h: u64 = 1469598103934665603;
    for b in id.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    let r = 0.55 + ((h & 0xff) as f32 / 255.0) * 0.35;
    let g = 0.55 + (((h >> 8) & 0xff) as f32 / 255.0) * 0.35;
    let b = 0.55 + (((h >> 16) & 0xff) as f32 / 255.0) * 0.35;
    [r, g, b]
}

pub fn render_document_png(
    camera: &CameraSpec,
    doc: &GeometryDocument,
    path: &Path,
) -> Result<RenderOutput, String> {
    render_internal(camera, &doc.objects, &doc.materials, path)
}

pub fn render_mesh_png(
    camera: &CameraSpec,
    objects: &[GeometryObject],
    path: &Path,
) -> Result<RenderOutput, String> {
    render_internal(camera, objects, &[], path)
}

fn render_internal(
    camera: &CameraSpec,
    objects: &[GeometryObject],
    materials: &[Material],
    path: &Path,
) -> Result<RenderOutput, String> {
    let w = camera.width.max(1) as usize;
    let h = camera.height.max(1) as usize;
    let mut buf = image::RgbImage::from_pixel(w as u32, h as u32, image::Rgb([22, 25, 34]));
    let mut zbuf = vec![f32::INFINITY; w * h];
    let fwd = norm(sub(camera.target, camera.position));
    let right = norm(cross(fwd, camera.up));
    let up = cross(right, fwd);
    if dot(right, right) < 0.5 {
        return Err("degenerate camera basis".into());
    }
    let f = (h as f32 * 0.5) / (camera.fov_y_deg.to_radians() * 0.5).tan();
    let light = norm([0.35, 0.75, 0.55]);
    let mut triangles_total = 0usize;
    let mut triangles_drawn = 0usize;
    let mut pixels_covered = 0usize;

    let project = |p: [f32; 3]| -> Option<[f32; 3]> {
        let rel = sub(p, camera.position);
        let cz = dot(rel, fwd);
        if cz <= 0.05 {
            return None;
        }
        let cx = dot(rel, right);
        let cy = dot(rel, up);
        Some([
            w as f32 * 0.5 + cx / cz * f,
            h as f32 * 0.5 - cy / cz * f,
            cz,
        ])
    };

    for obj in objects {
        let base = obj
            .material
            .as_ref()
            .and_then(|mid| materials.iter().find(|m| &m.id == mid))
            .map(|m| [m.base_color[0], m.base_color[1], m.base_color[2]])
            .unwrap_or_else(|| tint_for(&obj.id));
        for tri in obj.indices.as_chunks::<3>().0 {
            triangles_total += 1;
            let mut pts = [[0.0f32; 3]; 3];
            let mut ok = true;
            for k in 0..3 {
                let vi = tri[k] as usize * 3;
                if vi + 2 >= obj.vertices.len() {
                    ok = false;
                    break;
                }
                match project([obj.vertices[vi], obj.vertices[vi + 1], obj.vertices[vi + 2]]) {
                    Some(p) => pts[k] = p,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
            let a = [
                obj.vertices[tri[0] as usize * 3],
                obj.vertices[tri[0] as usize * 3 + 1],
                obj.vertices[tri[0] as usize * 3 + 2],
            ];
            let b = [
                obj.vertices[tri[1] as usize * 3],
                obj.vertices[tri[1] as usize * 3 + 1],
                obj.vertices[tri[1] as usize * 3 + 2],
            ];
            let c = [
                obj.vertices[tri[2] as usize * 3],
                obj.vertices[tri[2] as usize * 3 + 1],
                obj.vertices[tri[2] as usize * 3 + 2],
            ];
            let n = norm(cross(sub(b, a), sub(c, a)));
            let shade = 0.35 + 0.65 * dot(n, light).abs();
            let rgb = [
                ((base[0] * shade).clamp(0.0, 1.0) * 255.0) as u8,
                ((base[1] * shade).clamp(0.0, 1.0) * 255.0) as u8,
                ((base[2] * shade).clamp(0.0, 1.0) * 255.0) as u8,
            ];
            let minx = pts
                .iter()
                .map(|p| p[0])
                .fold(f32::INFINITY, f32::min)
                .floor()
                .max(0.0) as isize;
            let maxx = pts
                .iter()
                .map(|p| p[0])
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .min((w - 1) as f32) as isize;
            let miny = pts
                .iter()
                .map(|p| p[1])
                .fold(f32::INFINITY, f32::min)
                .floor()
                .max(0.0) as isize;
            let maxy = pts
                .iter()
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max)
                .ceil()
                .min((h - 1) as f32) as isize;
            if minx > maxx || miny > maxy {
                continue;
            }
            let (x0, y0) = (pts[0][0] as f64, pts[0][1] as f64);
            let (x1, y1) = (pts[1][0] as f64, pts[1][1] as f64);
            let (x2, y2) = (pts[2][0] as f64, pts[2][1] as f64);
            let area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0);
            if area.abs() < 1e-9 {
                continue;
            }
            let mut drew = false;
            for y in miny..=maxy {
                for x in minx..=maxx {
                    let px = x as f64 + 0.5;
                    let py = y as f64 + 0.5;
                    let w0 = ((x1 - px) * (y2 - py) - (x2 - px) * (y1 - py)) / area;
                    let w1 = ((x2 - px) * (y0 - py) - (x0 - px) * (y2 - py)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 {
                        continue;
                    }
                    let z = (w0 * pts[0][2] as f64 + w1 * pts[1][2] as f64 + w2 * pts[2][2] as f64)
                        as f32;
                    let idx = y as usize * w + x as usize;
                    if z < zbuf[idx] {
                        zbuf[idx] = z;
                        buf.put_pixel(x as u32, y as u32, image::Rgb(rgb));
                        drew = true;
                        pixels_covered += 1;
                    }
                }
            }
            if drew {
                triangles_drawn += 1;
            }
        }
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    buf.save(path)
        .map_err(|e| format!("save png {}: {e}", path.display()))?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let sha = Sha256::digest(&bytes);
    let sha256: String = sha.iter().map(|b| format!("{b:02x}")).collect();
    Ok(RenderOutput {
        view: camera.name.clone(),
        path: path.to_string_lossy().to_string(),
        width: camera.width,
        height: camera.height,
        sha256,
        triangles_total,
        triangles_drawn,
        pixels_covered,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_geometry::demo_character_document;

    #[test]
    fn front_and_back_renders_differ_and_camera_alignment_checks() {
        let dir = std::env::temp_dir().join(format!("studio-camera-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let views = canonical_views(160, 120);
        let mut doc = demo_character_document().unwrap();
        doc.add_object(studio_geometry::make_sword_mesh("Sword"))
            .unwrap();
        let sw = doc.get_object_mut("obj:weapon:sword").unwrap();
        sw.material = None;
        for v in sw.vertices.as_chunks_mut::<3>().0 {
            v[2] += 0.4;
        }
        let front = render_document_png(&views[0], &doc, &dir.join("front.png")).unwrap();
        let back = render_document_png(&views[1], &doc, &dir.join("back.png")).unwrap();
        assert!(
            front.pixels_covered > 100,
            "front pixels={}",
            front.pixels_covered
        );
        assert!(back.pixels_covered > 100);
        assert_ne!(front.sha256, back.sha256);
        assert!(Path::new(&front.path).is_file());
        let aligned = align_camera(&views[0], &views[0], 0.01);
        assert!(aligned.aligned, "{aligned:?}");
        let mut shifted = views[0].clone();
        shifted.position[0] += 0.25;
        let bad = align_camera(&views[0], &shifted, 0.01);
        assert!(!bad.aligned);
        assert!(!bad.reasons.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
