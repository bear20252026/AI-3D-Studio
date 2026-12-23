//! M3 底层几何读写：`*.geom.json` 文档中的网格对象、骨骼与材质。
//!
//! 支持：
//! - 读取 / 写入对象列表、顶点、索引、法线、UV、骨骼与材质；
//! - 校验有限值、索引越界、法线 / UV / skin 权重维度与权重和；
//! - 新增几何对象（如程序化生成的剑网格）并绑定到骨骼（全部顶点权重 = 1）；
//! - 原子保存与重载，保持对象 ID / 内容稳定。

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const GEOMETRY_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeometryDocument {
    #[serde(default = "default_schema")]
    pub schema_version: u32,
    #[serde(default)]
    pub objects: Vec<GeometryObject>,
    #[serde(default)]
    pub bones: Vec<Bone>,
    #[serde(default)]
    pub materials: Vec<Material>,
}

fn default_schema() -> u32 {
    GEOMETRY_SCHEMA_VERSION
}

impl Default for GeometryDocument {
    fn default() -> Self {
        Self {
            schema_version: GEOMETRY_SCHEMA_VERSION,
            objects: vec![],
            bones: vec![],
            materials: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeometryObject {
    pub id: String,
    pub name: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    #[serde(default)]
    pub normals: Vec<f32>,
    #[serde(default)]
    pub uvs: Vec<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<Skin>,
}

fn default_kind() -> String {
    "mesh".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Skin {
    /// 骨骼 ID → 每个顶点的权重（长度必须等于顶点数）。
    pub bone_weights: BTreeMap<String, Vec<f32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Bone {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    pub head: [f32; 3],
    pub tail: [f32; 3],
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Material {
    pub id: String,
    pub name: String,
    pub base_color: [f32; 4],
    #[serde(default)]
    pub metallic: f32,
    #[serde(default)]
    pub roughness: f32,
}

impl Material {
    pub fn steel() -> Self {
        Self {
            id: "mat:steel".into(),
            name: "Steel".into(),
            base_color: [0.62, 0.66, 0.72, 1.0],
            metallic: 1.0,
            roughness: 0.28,
        }
    }
}

/// 对象 / 骨骼 / 材质摘要（只读列表用）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ObjectSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub vertex_count: usize,
    pub triangle_count: usize,
    pub has_normals: bool,
    pub has_uvs: bool,
    pub material: Option<String>,
    pub bound_bones: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BoneSummary {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub head: [f32; 3],
    pub tail: [f32; 3],
}

impl GeometryDocument {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != GEOMETRY_SCHEMA_VERSION {
            return Err(format!(
                "不支持的几何文档 schema_version={}",
                self.schema_version
            ));
        }
        // 预构建材质 / 骨骼 ID 集合，避免逐对象 / 逐骨骼线性扫描。
        let material_ids: std::collections::HashSet<&str> =
            self.materials.iter().map(|m| m.id.as_str()).collect();
        let bone_ids_lookup: std::collections::HashSet<&str> =
            self.bones.iter().map(|b| b.id.as_str()).collect();
        let mut obj_ids = std::collections::HashSet::new();
        for o in &self.objects {
            if o.id.trim().is_empty() || !obj_ids.insert(o.id.as_str()) {
                return Err(format!("对象 ID 为空或重复: {}", o.id));
            }
            if o.vertices.is_empty() || o.vertices.len() % 3 != 0 {
                return Err(format!("对象 {} vertices 长度必须为非零 3 的倍数", o.id));
            }
            if !o.vertices.iter().all(|v| v.is_finite()) {
                return Err(format!("对象 {} vertices 含非有限值", o.id));
            }
            let vcount = o.vertices.len() / 3;
            if o.indices.is_empty() || o.indices.len() % 3 != 0 {
                return Err(format!("对象 {} indices 长度必须为非零 3 的倍数", o.id));
            }
            if let Some(bad) = o.indices.iter().find(|&&i| i as usize >= vcount) {
                return Err(format!("对象 {} indices 越界: {} >= {}", o.id, bad, vcount));
            }
            if !o.normals.is_empty() {
                if o.normals.len() != o.vertices.len() {
                    return Err(format!("对象 {} normals 维度必须与 vertices 一致", o.id));
                }
                if !o.normals.iter().all(|v| v.is_finite()) {
                    return Err(format!("对象 {} normals 含非有限值", o.id));
                }
                for v in o.normals.as_chunks::<3>().0 {
                    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    if len < 1e-5 {
                        return Err(format!("对象 {} 法线长度为 0", o.id));
                    }
                }
            }
            if !o.uvs.is_empty() {
                if o.uvs.len() != vcount * 2 {
                    return Err(format!("对象 {} uvs 长度必须为顶点数 * 2", o.id));
                }
                if !o.uvs.iter().all(|v| v.is_finite()) {
                    return Err(format!("对象 {} uvs 含非有限值", o.id));
                }
            }
            if let Some(mat) = &o.material {
                if !material_ids.contains(mat.as_str()) {
                    return Err(format!("对象 {} 引用了不存在的材质 {}", o.id, mat));
                }
            }
            if let Some(skin) = &o.skin {
                let mut sum = vec![0.0f32; vcount];
                for (bone, weights) in &skin.bone_weights {
                    if !bone_ids_lookup.contains(bone.as_str()) {
                        return Err(format!("对象 {} 绑定了不存在的骨骼 {}", o.id, bone));
                    }
                    if weights.len() != vcount {
                        return Err(format!(
                            "对象 {} 骨骼 {} 权重数 {} != 顶点数 {}",
                            o.id,
                            bone,
                            weights.len(),
                            vcount
                        ));
                    }
                    for (i, w) in weights.iter().enumerate() {
                        if !w.is_finite() || *w < 0.0 || *w > 1.0001 {
                            return Err(format!(
                                "对象 {} 骨骼 {} 顶点 {} 权重非法: {}",
                                o.id, bone, i, w
                            ));
                        }
                        sum[i] += *w;
                    }
                }
                if !skin.bone_weights.is_empty() {
                    for (i, s) in sum.iter().enumerate() {
                        if (*s - 1.0).abs() > 1e-3 {
                            return Err(format!("对象 {} 顶点 {} 权重和 {:.4} != 1", o.id, i, s));
                        }
                    }
                }
            }
        }
        let mut bone_ids = std::collections::HashSet::new();
        for b in &self.bones {
            if b.id.trim().is_empty() || !bone_ids.insert(b.id.as_str()) {
                return Err(format!("骨骼 ID 为空或重复: {}", b.id));
            }
            if !b.head.iter().chain(b.tail.iter()).all(|v| v.is_finite()) {
                return Err(format!("骨骼 {} 含非有限值", b.id));
            }
        }
        for b in &self.bones {
            if let Some(parent) = &b.parent {
                if !bone_ids.contains(parent.as_str()) {
                    return Err(format!("骨骼 {} 的父骨骼 {} 不存在", b.id, parent));
                }
                if parent == &b.id {
                    return Err(format!("骨骼 {} 不可能是自身父骨骼", b.id));
                }
            }
        }
        let mut mat_ids = std::collections::HashSet::new();
        for m in &self.materials {
            if m.id.trim().is_empty() || !mat_ids.insert(m.id.as_str()) {
                return Err(format!("材质 ID 为空或重复: {}", m.id));
            }
            if !m.base_color.iter().all(|v| v.is_finite())
                || !m.metallic.is_finite()
                || !m.roughness.is_finite()
            {
                return Err(format!("材质 {} 含非有限值", m.id));
            }
        }
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取几何文件失败: {e}"))?;
        let doc: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("解析几何文件失败: {e}"))?;
        doc.validate()?;
        Ok(doc)
    }

    pub fn write_atomic(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {e}"))?;
        }
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let bytes = serde_json::to_vec(self).map_err(|e| format!("序列化失败: {e}"))?;
        std::fs::write(&tmp, bytes).map_err(|e| format!("写入临时几何文件失败: {e}"))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("替换几何文件失败: {e}"))?;
        Ok(())
    }

    pub fn list_objects(&self) -> Vec<ObjectSummary> {
        self.objects
            .iter()
            .map(|o| ObjectSummary {
                id: o.id.clone(),
                name: o.name.clone(),
                kind: o.kind.clone(),
                vertex_count: o.vertices.len() / 3,
                triangle_count: o.indices.len() / 3,
                has_normals: !o.normals.is_empty(),
                has_uvs: !o.uvs.is_empty(),
                material: o.material.clone(),
                bound_bones: o
                    .skin
                    .as_ref()
                    .map(|s| s.bone_weights.keys().cloned().collect())
                    .unwrap_or_default(),
            })
            .collect()
    }

    pub fn get_object(&self, id: &str) -> Result<&GeometryObject, String> {
        self.objects
            .iter()
            .find(|o| o.id == id)
            .ok_or_else(|| format!("对象不存在: {id}"))
    }

    pub fn get_object_mut(&mut self, id: &str) -> Result<&mut GeometryObject, String> {
        self.objects
            .iter_mut()
            .find(|o| o.id == id)
            .ok_or_else(|| format!("对象不存在: {id}"))
    }

    /// 写入完整网格数据（按对象 ID 更新，不存在则新增）。写后校验。
    #[allow(clippy::too_many_arguments)]
    pub fn write_mesh(
        &mut self,
        id: &str,
        name: &str,
        vertices: Vec<f32>,
        indices: Vec<u32>,
        normals: Vec<f32>,
        uvs: Vec<f32>,
        material: Option<String>,
    ) -> Result<(), String> {
        let mut obj = GeometryObject {
            id: id.to_string(),
            name: name.to_string(),
            kind: "mesh".to_string(),
            vertices,
            indices,
            normals,
            uvs,
            material,
            skin: None,
        };
        if let Some(existing) = self.objects.iter_mut().find(|o| o.id == id) {
            // 覆盖几何数据时清空旧绑定，调用方需重新绑定（避免顶点数变化导致权重错位）。
            obj.skin = existing.skin.clone().filter(|s| {
                s.bone_weights
                    .values()
                    .all(|w| w.len() == obj.vertices.len() / 3)
            });
            *existing = obj;
        } else {
            self.objects.push(obj);
        }
        self.validate()
    }

    pub fn add_object(&mut self, obj: GeometryObject) -> Result<(), String> {
        if self.objects.iter().any(|o| o.id == obj.id) {
            return Err(format!("对象已存在: {}", obj.id));
        }
        self.objects.push(obj);
        if let Err(e) = self.validate() {
            self.objects.pop();
            return Err(e);
        }
        Ok(())
    }

    pub fn add_bone(&mut self, bone: Bone) -> Result<(), String> {
        if self.bones.iter().any(|b| b.id == bone.id) {
            return Err(format!("骨骼已存在: {}", bone.id));
        }
        self.bones.push(bone);
        self.validate()
    }

    pub fn add_material(&mut self, material: Material) -> Result<(), String> {
        if self.materials.iter().any(|m| m.id == material.id) {
            return Err(format!("材质已存在: {}", material.id));
        }
        self.materials.push(material);
        self.validate()
    }

    /// 将对象所有顶点绑定到指定骨骼（权重 1.0）；对象必须存在且骨骼必须在骨架中。
    pub fn bind_object_to_bone(&mut self, object_id: &str, bone_id: &str) -> Result<(), String> {
        if !self.bones.iter().any(|b| b.id == bone_id) {
            return Err(format!("骨骼不存在: {bone_id}"));
        }
        let obj = self.get_object_mut(object_id)?;
        let vcount = obj.vertices.len() / 3;
        let mut bone_weights = BTreeMap::new();
        bone_weights.insert(bone_id.to_string(), vec![1.0f32; vcount]);
        obj.skin = Some(Skin { bone_weights });
        self.validate()
    }

    /// 读取对象的骨骼权重（便于几何 / 版本层做共享骨骼依赖检查）。
    pub fn object_bone_dependencies(&self, object_id: &str) -> Result<Vec<String>, String> {
        let obj = self.get_object(object_id)?;
        Ok(obj
            .skin
            .as_ref()
            .map(|s| s.bone_weights.keys().cloned().collect())
            .unwrap_or_default())
    }

    pub fn bones_summary(&self) -> Vec<BoneSummary> {
        self.bones
            .iter()
            .map(|b| BoneSummary {
                id: b.id.clone(),
                name: b.name.clone(),
                parent: b.parent.clone(),
                head: b.head,
                tail: b.tail,
            })
            .collect()
    }
}

/// 程序化生成剑网格（沿 +Y：握柄、护手、剑身三段盒子；中心在原点，剑身朝 +Y）。
/// 顶点法线 / UV 完整，可直接用于演示“生成剑 → 绑定手部”。
pub fn make_sword_mesh(name: &str) -> GeometryObject {
    let mut vertices = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut indices = Vec::new();

    // 盒子：中心 (cx,cy,cz)，半尺寸 (hx,hy,hz)。每个面 4 顶点，2 三角形。
    fn add_box(
        vertices: &mut Vec<f32>,
        normals: &mut Vec<f32>,
        uvs: &mut Vec<f32>,
        indices: &mut Vec<u32>,
        center: [f32; 3],
        half: [f32; 3],
    ) {
        // 6 个面：法线、四个角偏移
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
        for (normal, corners) in faces {
            let base = (vertices.len() / 3) as u32;
            for (ci, c) in corners.iter().enumerate() {
                vertices.extend_from_slice(&[
                    center[0] + c[0] * half[0],
                    center[1] + c[1] * half[1],
                    center[2] + c[2] * half[2],
                ]);
                normals.extend_from_slice(&normal);
                let (u, v) = match ci {
                    0 => (0.0, 0.0),
                    1 => (1.0, 0.0),
                    2 => (1.0, 1.0),
                    _ => (0.0, 1.0),
                };
                uvs.extend_from_slice(&[u, v]);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    // 握柄 (-0.45..-0.05)，护手 (-0.05..0.05)，剑身 (0.05..0.95) 与尖端 (0.95..1.05)
    add_box(
        &mut vertices,
        &mut normals,
        &mut uvs,
        &mut indices,
        [0.0, -0.25, 0.0],
        [0.03, 0.20, 0.03],
    );
    add_box(
        &mut vertices,
        &mut normals,
        &mut uvs,
        &mut indices,
        [0.0, 0.0, 0.0],
        [0.18, 0.03, 0.05],
    );
    add_box(
        &mut vertices,
        &mut normals,
        &mut uvs,
        &mut indices,
        [0.0, 0.48, 0.0],
        [0.06, 0.43, 0.012],
    );
    add_box(
        &mut vertices,
        &mut normals,
        &mut uvs,
        &mut indices,
        [0.0, 0.98, 0.0],
        [0.015, 0.075, 0.008],
    );

    GeometryObject {
        id: "obj:weapon:sword".to_string(),
        name: name.to_string(),
        kind: "mesh".to_string(),
        vertices,
        indices,
        normals,
        uvs,
        material: Some("mat:steel".to_string()),
        skin: None,
    }
}

/// 带默认人体骨骼（`spine` → `hand_r`）与钢材质的空文档，演示剑绑定手部。
pub fn demo_character_document() -> Result<GeometryDocument, String> {
    let mut doc = GeometryDocument::new();
    doc.add_material(Material::steel())?;
    doc.add_bone(Bone {
        id: "bone:spine".into(),
        name: "spine".into(),
        parent: None,
        head: [0.0, 0.9, 0.0],
        tail: [0.0, 1.25, 0.0],
    })?;
    doc.add_bone(Bone {
        id: "bone:hand_r".into(),
        name: "hand_r".into(),
        parent: Some("bone:spine".into()),
        head: [0.28, 1.1, 0.05],
        tail: [0.28, 0.92, 0.10],
    })?;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sword_generation_has_valid_geometry_and_normals() {
        let sword = make_sword_mesh("Sword");
        let doc = demo_character_document().unwrap();
        let mut d = doc.clone();
        d.add_object(sword).unwrap();
        d.validate().unwrap();
        let obj = d.get_object("obj:weapon:sword").unwrap();
        assert_eq!(obj.vertices.len(), 96 * 3);
        assert_eq!(obj.normals.len(), 96 * 3);
        assert_eq!(obj.uvs.len(), 96 * 2);
        assert_eq!(obj.indices.len(), 48 * 3);
        assert!(d.list_objects()[0].bound_bones.is_empty());
    }

    #[test]
    fn bind_sword_to_hand_then_roundtrip_and_validate() {
        let mut doc = demo_character_document().unwrap();
        doc.add_object(make_sword_mesh("Sword")).unwrap();
        doc.bind_object_to_bone("obj:weapon:sword", "bone:hand_r")
            .unwrap();
        assert_eq!(
            doc.object_bone_dependencies("obj:weapon:sword").unwrap(),
            vec!["bone:hand_r"]
        );
        let obj = doc.get_object("obj:weapon:sword").unwrap();
        assert!(obj.skin.as_ref().unwrap().bone_weights["bone:hand_r"]
            .iter()
            .all(|w| *w == 1.0));
        let dir = std::env::temp_dir().join(format!(
            "studio-geom-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("character.geom.json");
        doc.write_atomic(&path).unwrap();
        let reloaded = GeometryDocument::read(&path).unwrap();
        assert_eq!(doc, reloaded);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn validation_rejects_bad_indices_and_weights() {
        let mut doc = demo_character_document().unwrap();
        doc.add_object(make_sword_mesh("Sword")).unwrap();
        let mut bad = doc.clone();
        bad.objects[0].indices[0] = 999;
        assert!(bad.validate().unwrap_err().contains("越界"));
        let mut bad2 = doc.clone();
        bad2.bind_object_to_bone("obj:weapon:sword", "bone:hand_r")
            .unwrap();
        bad2.objects[0]
            .skin
            .as_mut()
            .unwrap()
            .bone_weights
            .get_mut("bone:hand_r")
            .unwrap()[0] = 0.2;
        assert!(bad2.validate().unwrap_err().contains("权重和"));
        assert!(doc
            .write_mesh(
                "obj:bad",
                "bad",
                vec![0.0, 0.0, 0.0],
                vec![0, 1, 2],
                vec![],
                vec![],
                None
            )
            .is_err());
        assert!(doc
            .bind_object_to_bone("obj:weapon:sword", "bone:missing")
            .is_err());
    }
}
