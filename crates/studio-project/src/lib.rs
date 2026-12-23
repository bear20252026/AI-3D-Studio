//! 原版 `.humanoit` 只读适配层（M3/M4/M6 数据入口）。
//!
//! 归档格式（已对 `output/Lilia-Contact.humanoit` 只读核对）：
//! - `project.json`：角色/参数/衣柜哈希/5 个参考图 attachments；
//! - `wardrobe.json`：24 个衣柜条目，其中 23 个含 `geometry.parts[]`（positions + indices）；
//! - `assets/<sha256>`：附件二进制，文件名即 SHA-256。
//!
//! 本模块只以 `&[u8]`/只读文件方式解析，**从不写回原归档**；任何扩展只能通过
//! [`HumanoitArchive::export_sidecar`] 写入独立 sidecar 目录。

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use studio_geometry::{GeometryDocument, GeometryObject, Material};

#[derive(Debug, Clone)]
pub struct ProjectError {
    pub code: String,
    pub message: String,
}
impl ProjectError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}
impl std::fmt::Display for ProjectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for ProjectError {}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct HumanoitSummary {
    pub archive_sha256: String,
    pub name: String,
    pub version: u64,
    pub preset: String,
    pub engine: String,
    pub render_style: String,
    pub wardrobe_hash: String,
    pub wardrobe_items: usize,
    pub visible_items: usize,
    pub geometry_items: usize,
    pub geometry_parts: usize,
    pub geometry_vertices: usize,
    pub geometry_triangles: usize,
    pub selected_item: Option<String>,
    pub attachments: usize,
    pub assets: usize,
    pub asset_bytes: usize,
    pub verified_assets: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdapterContract {
    pub source_archive_sha256: String,
    pub geometry_objects: usize,
    pub materials: usize,
    pub skeleton_embedded: bool,
    pub skin_weights_embedded: bool,
    pub runtime_meshes_embedded: bool,
    pub writable_to_archive: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    pub data: Vec<u8>,
}

/// 读取并校验完整 ZIP（中央目录 / local header / CRC32 / 解压大小 / 条目名安全）。
pub fn read_zip(bytes: &[u8]) -> Result<Vec<ZipEntry>, ProjectError> {
    const EOCD: u32 = 0x0605_4b50;
    const CDH: u32 = 0x0201_4b50;
    const LFH: u32 = 0x0403_4b50;
    if bytes.len() < 22 {
        return Err(ProjectError::new("zip_format", "归档过短，缺少 ZIP EOCD"));
    }
    let min_pos = bytes.len().saturating_sub(65_557);
    let eocd = (min_pos..bytes.len() - 3)
        .rev()
        .find(|&i| u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) == EOCD)
        .ok_or_else(|| ProjectError::new("zip_format", "找不到 ZIP EOCD 记录"))?;
    let entries_total =
        u16::from_le_bytes(bytes[eocd + 10..eocd + 12].try_into().unwrap()) as usize;
    let cd_size = u32::from_le_bytes(bytes[eocd + 12..eocd + 16].try_into().unwrap()) as usize;
    let cd_offset = u32::from_le_bytes(bytes[eocd + 16..eocd + 20].try_into().unwrap()) as usize;
    if cd_offset
        .checked_add(cd_size)
        .map(|e| e > bytes.len())
        .unwrap_or(true)
    {
        return Err(ProjectError::new("zip_format", "中央目录越界"));
    }
    let mut out = Vec::with_capacity(entries_total);
    let mut pos = cd_offset;
    let mut seen = BTreeSet::new();
    let mut total_uncomp: usize = 0;
    for idx in 0..entries_total {
        if pos + 46 > bytes.len()
            || u32::from_le_bytes(bytes[pos..pos + 4].try_into().unwrap()) != CDH
        {
            return Err(ProjectError::new(
                "zip_format",
                format!("中央目录条目 {idx} 损坏"),
            ));
        }
        let method = u16::from_le_bytes(bytes[pos + 10..pos + 12].try_into().unwrap());
        let crc_expected = u32::from_le_bytes(bytes[pos + 16..pos + 20].try_into().unwrap());
        let comp_size = u32::from_le_bytes(bytes[pos + 20..pos + 24].try_into().unwrap()) as usize;
        let uncomp_size =
            u32::from_le_bytes(bytes[pos + 24..pos + 28].try_into().unwrap()) as usize;
        let name_len = u16::from_le_bytes(bytes[pos + 28..pos + 30].try_into().unwrap()) as usize;
        let extra_len = u16::from_le_bytes(bytes[pos + 30..pos + 32].try_into().unwrap()) as usize;
        let comment_len =
            u16::from_le_bytes(bytes[pos + 32..pos + 34].try_into().unwrap()) as usize;
        let lfh_offset = u32::from_le_bytes(bytes[pos + 42..pos + 46].try_into().unwrap()) as usize;
        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| ProjectError::new("zip_format", "条目名越界"))?;
        if name_end > bytes.len() {
            return Err(ProjectError::new("zip_format", "条目名越界"));
        }
        let name = std::str::from_utf8(&bytes[name_start..name_end])
            .map_err(|_| ProjectError::new("zip_format", "条目名不是 UTF-8"))?
            .to_string();
        if name.starts_with('/')
            || name.contains('\\')
            || name
                .split('/')
                .any(|seg| seg == ".." || seg.is_empty() && name.ends_with('/'))
        {
            return Err(ProjectError::new(
                "zip_unsafe_path",
                format!("不安全条目名: {name}"),
            ));
        }
        if !seen.insert(name.clone()) {
            return Err(ProjectError::new("zip_format", format!("重复条目: {name}")));
        }
        total_uncomp = total_uncomp
            .checked_add(uncomp_size)
            .ok_or_else(|| ProjectError::new("zip_format", "解压总大小溢出"))?;
        if total_uncomp > 256 * 1024 * 1024 {
            return Err(ProjectError::new(
                "zip_too_large",
                "归档解压总大小超过 256MiB 上限",
            ));
        }
        if lfh_offset + 30 > bytes.len()
            || u32::from_le_bytes(bytes[lfh_offset..lfh_offset + 4].try_into().unwrap()) != LFH
        {
            return Err(ProjectError::new(
                "zip_format",
                format!("条目 {name} local header 损坏"),
            ));
        }
        let l_name_len =
            u16::from_le_bytes(bytes[lfh_offset + 26..lfh_offset + 28].try_into().unwrap())
                as usize;
        let l_extra_len =
            u16::from_le_bytes(bytes[lfh_offset + 28..lfh_offset + 30].try_into().unwrap())
                as usize;
        let data_start = lfh_offset + 30 + l_name_len + l_extra_len;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| ProjectError::new("zip_format", "条目数据越界"))?;
        if data_end > bytes.len() {
            return Err(ProjectError::new(
                "zip_format",
                format!("条目 {name} 数据越界"),
            ));
        }
        let compressed = &bytes[data_start..data_end];
        let data = match method {
            0 => compressed.to_vec(),
            8 => {
                let mut d = DeflateDecoder::new(compressed);
                let mut v = Vec::with_capacity(uncomp_size.min(16 * 1024 * 1024));
                d.read_to_end(&mut v).map_err(|e| {
                    ProjectError::new("zip_decompress", format!("条目 {name} 解压失败: {e}"))
                })?;
                v
            }
            other => {
                return Err(ProjectError::new(
                    "zip_method",
                    format!("条目 {name} 使用不支持的压缩方法 {other}"),
                ))
            }
        };
        if data.len() != uncomp_size {
            return Err(ProjectError::new(
                "zip_size_mismatch",
                format!(
                    "条目 {name} 解压大小 {} != 声明 {}",
                    data.len(),
                    uncomp_size
                ),
            ));
        }
        let crc_actual = crc32fast::hash(&data);
        if crc_actual != crc_expected {
            return Err(ProjectError::new(
                "zip_crc_mismatch",
                format!("条目 {name} CRC32 不符"),
            ));
        }
        out.push(ZipEntry { name, data });
        pos = name_end + extra_len + comment_len;
    }
    Ok(out)
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn parse_hex_color(s: &str) -> Option<[f32; 4]> {
    let t = s.trim().strip_prefix('#')?;
    let (r, g, b) = match t.len() {
        6 => (
            u8::from_str_radix(&t[0..2], 16).ok()?,
            u8::from_str_radix(&t[2..4], 16).ok()?,
            u8::from_str_radix(&t[4..6], 16).ok()?,
        ),
        8 => (
            u8::from_str_radix(&t[0..2], 16).ok()?,
            u8::from_str_radix(&t[2..4], 16).ok()?,
            u8::from_str_radix(&t[4..6], 16).ok()?,
        ),
        _ => return None,
    };
    Some([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0])
}

/// 只读加载并校验后的 `.humanoit` 归档。
#[derive(Debug, Clone)]
pub struct HumanoitArchive {
    pub path: Option<PathBuf>,
    pub archive_sha256: String,
    pub summary: HumanoitSummary,
    pub project: Value,
    pub wardrobe: Value,
    pub asset_hashes: BTreeMap<String, String>,
}

impl HumanoitArchive {
    /// 只读打开文件并解析；绝不写入原路径。
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ProjectError> {
        let p = path.as_ref();
        let bytes = std::fs::read(p)
            .map_err(|e| ProjectError::new("io", format!("读取归档失败 {}: {e}", p.display())))?;
        let mut a = Self::from_bytes(&bytes)?;
        a.path = Some(p.to_path_buf());
        Ok(a)
    }

    /// 从内存字节解析并执行 ZIP/CRC/资产哈希/结构校验。
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ProjectError> {
        let archive_sha256 = sha256_hex(bytes);
        let entries = read_zip(bytes)?;
        let mut map = BTreeMap::new();
        for e in entries {
            map.insert(e.name, e.data);
        }
        let project_bytes = map
            .get("project.json")
            .ok_or_else(|| ProjectError::new("archive_missing", "缺少 project.json"))?;
        let wardrobe_bytes = map
            .get("wardrobe.json")
            .ok_or_else(|| ProjectError::new("archive_missing", "缺少 wardrobe.json"))?;
        let project: Value = serde_json::from_slice(project_bytes)
            .map_err(|e| ProjectError::new("json_invalid", format!("project.json 非法: {e}")))?;
        let wardrobe: Value = serde_json::from_slice(wardrobe_bytes)
            .map_err(|e| ProjectError::new("json_invalid", format!("wardrobe.json 非法: {e}")))?;

        let mut asset_hashes = BTreeMap::new();
        let mut asset_bytes = 0usize;
        for (name, data) in &map {
            if let Some(asset_name) = name.strip_prefix("assets/") {
                if asset_name.len() != 64
                    || !asset_name
                        .chars()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
                {
                    return Err(ProjectError::new(
                        "asset_name_invalid",
                        format!("资产文件名不是 64 位小写 sha256: {name}"),
                    ));
                }
                let actual = sha256_hex(data);
                if actual != asset_name {
                    return Err(ProjectError::new(
                        "asset_hash_mismatch",
                        format!("资产哈希不匹配: {name} 实际 {actual}"),
                    ));
                }
                asset_hashes.insert(asset_name.to_string(), actual);
                asset_bytes += data.len();
            }
        }
        // attachments 中的每个 id 必须存在对应资产条目。
        let attachments = project
            .get("attachments")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                ProjectError::new("project_schema", "project.json 缺少 attachments 对象")
            })?;
        for (key, att) in attachments {
            let id = att.get("id").and_then(Value::as_str).ok_or_else(|| {
                ProjectError::new("project_schema", format!("attachment {key} 缺少 id"))
            })?;
            if !asset_hashes.contains_key(id) {
                return Err(ProjectError::new(
                    "asset_missing",
                    format!("attachment {key} 引用的资产 {id} 不存在"),
                ));
            }
        }
        let items = wardrobe
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| ProjectError::new("wardrobe_schema", "wardrobe.json 缺少 items 数组"))?;
        let selected_item = wardrobe
            .get("selected")
            .and_then(Value::as_str)
            .map(|s| s.to_string());
        if let Some(sel) = &selected_item {
            let exists = items
                .iter()
                .any(|i| i.get("id").and_then(Value::as_str) == Some(sel.as_str()));
            if !exists {
                return Err(ProjectError::new(
                    "wardrobe_schema",
                    format!("selected 条目 {sel} 不在 items 中"),
                ));
            }
        }
        let mut geometry_items = 0usize;
        let mut geometry_parts = 0usize;
        let mut geometry_vertices = 0usize;
        let mut geometry_triangles = 0usize;
        for item in items {
            if let Some(parts) = item.pointer("/geometry/parts").and_then(Value::as_array) {
                if !parts.is_empty() {
                    geometry_items += 1;
                    geometry_parts += parts.len();
                }
                for p in parts {
                    let pos = p
                        .get("positions")
                        .and_then(Value::as_array)
                        .map(|v| v.len())
                        .unwrap_or(0);
                    let idx = p
                        .get("indices")
                        .and_then(Value::as_array)
                        .map(|v| v.len())
                        .unwrap_or(0);
                    geometry_vertices += pos / 3;
                    geometry_triangles += idx / 3;
                }
            }
        }
        let summary = HumanoitSummary {
            archive_sha256: archive_sha256.clone(),
            name: project
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            version: project.get("version").and_then(Value::as_u64).unwrap_or(0),
            preset: project
                .get("preset")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            engine: project
                .get("engine")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            render_style: project
                .pointer("/look/renderStyle")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            wardrobe_hash: project
                .get("wardrobeHash")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            wardrobe_items: items.len(),
            visible_items: items
                .iter()
                .filter(|i| i.get("visible").and_then(Value::as_bool).unwrap_or(true))
                .count(),
            geometry_items,
            geometry_parts,
            geometry_vertices,
            geometry_triangles,
            selected_item,
            attachments: attachments.len(),
            assets: asset_hashes.len(),
            asset_bytes,
            verified_assets: asset_hashes.len(),
        };
        Ok(Self {
            path: None,
            archive_sha256,
            summary,
            project,
            wardrobe,
            asset_hashes,
        })
    }

    /// 明确 adapter 契约：原归档不包含运行期骨架/蒙皮，仅含衣柜部件网格与参数。
    pub fn adapter_contract(&self) -> AdapterContract {
        AdapterContract {
            source_archive_sha256: self.archive_sha256.clone(),
            geometry_objects: self.summary.geometry_parts,
            materials: self.summary.wardrobe_items,
            skeleton_embedded: false,
            skin_weights_embedded: false,
            runtime_meshes_embedded: false,
            writable_to_archive: false,
            notes: vec![
                "归档内 wardrobe.json 提供 23 个条目/156 个 part 的 positions+indices；不包含运行期骨架、蒙皮权重或身体/服装模拟后最终网格。".into(),
                "映射对象 ID 为 obj:humanoit:<item-uuid>:part-<n>；材质来自各 part region 的 material.color/roughness/metalness。".into(),
                "原 .humanoit 文件严格只读；剑/扩展对象/骨骼与 revision 只能写到同目录 sidecar 或新 .geom.json，不写回归档。".into(),
                "真实场景接入仍需在原版 worker 内把修订后的扩展对象映射回运行时骨架/场景，本 crate 不声称已实现该运行时桥接。".into(),
            ],
        }
    }

    /// 将真实归档衣柜几何映射为 `studio-geometry` 文档（不含运行期骨架/蒙皮，保持对应约束）。
    pub fn geometry_document(&self) -> Result<GeometryDocument, ProjectError> {
        let items = self
            .wardrobe
            .get("items")
            .and_then(Value::as_array)
            .ok_or_else(|| ProjectError::new("wardrobe_schema", "wardrobe.json 缺少 items"))?;
        let mut doc = GeometryDocument::new();
        let mut material_ids = BTreeSet::new();
        for item in items.iter() {
            let item_id = item.get("id").and_then(Value::as_str).unwrap_or("unknown");
            let item_name = item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Humanoit item");
            let regions = item.get("regions").and_then(Value::as_object);
            let material_id = format!("mat:humanoit:{item_id}");
            if material_ids.insert(material_id.clone()) {
                let mut base_color = [0.75, 0.75, 0.80, 1.0];
                let mut roughness = 0.5;
                let mut metallic = 0.0;
                if let Some(regs) = regions {
                    if let Some(mat) = regs.values().find_map(|r| r.get("material")) {
                        if let Some(c) = mat
                            .get("color")
                            .and_then(Value::as_str)
                            .and_then(parse_hex_color)
                        {
                            base_color = c;
                        }
                        roughness =
                            mat.get("roughness").and_then(Value::as_f64).unwrap_or(0.5) as f32;
                        metallic =
                            mat.get("metalness").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    }
                }
                doc.materials.push(Material {
                    id: material_id.clone(),
                    name: item_name.to_string(),
                    base_color,
                    metallic,
                    roughness,
                });
            }
            let parts = match item.pointer("/geometry/parts").and_then(Value::as_array) {
                Some(p) => p,
                None => continue,
            };
            for (part_idx, part) in parts.iter().enumerate() {
                let region = part.get("region").and_then(Value::as_str).unwrap_or("part");
                let mut vertices = Vec::new();
                for v in part
                    .get("positions")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        ProjectError::new(
                            "geometry_invalid",
                            format!("{item_id} part {part_idx} 缺少 positions"),
                        )
                    })?
                {
                    vertices.push(v.as_f64().ok_or_else(|| {
                        ProjectError::new("geometry_invalid", "positions 含非数值")
                    })? as f32);
                }
                let mut indices = Vec::new();
                for v in part
                    .get("indices")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        ProjectError::new(
                            "geometry_invalid",
                            format!("{item_id} part {part_idx} 缺少 indices"),
                        )
                    })?
                {
                    indices.push(
                        v.as_u64().ok_or_else(|| {
                            ProjectError::new("geometry_invalid", "indices 含非整数")
                        })? as u32,
                    );
                }
                doc.objects.push(GeometryObject {
                    id: format!("obj:humanoit:{item_id}:part-{part_idx}"),
                    name: format!("{item_name} [{region}] #{part_idx}"),
                    kind: "humanoit_wardrobe_part".into(),
                    vertices,
                    indices,
                    normals: vec![],
                    uvs: vec![],
                    material: Some(material_id.clone()),
                    skin: None,
                });
            }
        }
        doc.validate().map_err(|e| {
            ProjectError::new("geometry_invalid", format!("归档几何映射校验失败: {e}"))
        })?;
        Ok(doc)
    }

    /// 将只读导入的几何与 manifest sidecar 写到独立目录，不修改原 `.humanoit`。
    pub fn export_sidecar(&self, out_dir: &Path) -> Result<(PathBuf, PathBuf), ProjectError> {
        std::fs::create_dir_all(out_dir)
            .map_err(|e| ProjectError::new("io", format!("创建 sidecar 目录失败: {e}")))?;
        let doc = self.geometry_document()?;
        let geom_path = out_dir.join("imported.geom.json");
        doc.write_atomic(&geom_path)
            .map_err(|e| ProjectError::new("io", format!("写 sidecar 几何失败: {e}")))?;
        let manifest_path = out_dir.join("imported.sidecar.json");
        let manifest = serde_json::json!({
            "schema_version": 1,
            "source": {"kind": "humanoit_archive_readonly", "path": self.path, "sha256": self.archive_sha256, "writable_back": false},
            "summary": self.summary,
            "adapter": self.adapter_contract(),
            "geometry_file": "imported.geom.json",
            "geometry_document_sha256": sha256_hex(&serde_json::to_vec(&doc).map_err(|e| ProjectError::new("internal", e.to_string()))?),
        });
        std::fs::write(
            &manifest_path,
            serde_json::to_vec_pretty(&manifest)
                .map_err(|e| ProjectError::new("internal", e.to_string()))?,
        )
        .map_err(|e| ProjectError::new("io", format!("写 sidecar manifest 失败: {e}")))?;
        Ok((geom_path, manifest_path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lilia_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../output/Lilia-Contact.humanoit")
    }

    #[test]
    fn reads_real_lilia_archive_readonly_and_maps_geometry() {
        let path = lilia_path();
        let before = std::fs::read(&path).unwrap();
        let before_sha = sha256_hex(&before);
        let ar = HumanoitArchive::open(&path).unwrap();
        let s = &ar.summary;
        assert_eq!(s.name, "霜翎 · Lilia 03");
        assert_eq!(s.version, 3);
        assert_eq!(s.preset, "anime");
        assert_eq!(s.engine, "epic");
        assert_eq!(s.render_style, "anime");
        assert_eq!(s.wardrobe_items, 24);
        assert_eq!(s.visible_items, 24);
        assert!(s.geometry_items > 0);
        assert_eq!(s.geometry_parts, 156);
        assert_eq!(s.geometry_vertices, 196_920);
        assert_eq!(s.geometry_triangles, 358_398);
        assert_eq!(s.attachments, 5);
        assert_eq!(s.assets, 5);
        assert_eq!(s.verified_assets, 5);
        assert!(s.asset_bytes > 0);
        assert_eq!(s.archive_sha256, before_sha);
        assert_eq!(ar.adapter_contract().geometry_objects, 156);
        assert!(!ar.adapter_contract().skeleton_embedded);
        assert!(!ar.adapter_contract().writable_to_archive);

        let doc = ar.geometry_document().unwrap();
        assert_eq!(doc.objects.len(), 156);
        assert_eq!(doc.materials.len(), 24);
        doc.validate().unwrap();

        // 只读导入后扩展：在 sidecar 目录新增骨骼与剑并绑定，保存重载，原归档哈希必须不变。
        let dir =
            std::env::temp_dir().join(format!("studio-project-sidecar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (geom_path, manifest_path) = ar.export_sidecar(&dir).unwrap();
        let mut imported = GeometryDocument::read(&geom_path).unwrap();
        imported.bones.push(studio_geometry::Bone {
            id: "bone:hand_r".into(),
            name: "hand_r".into(),
            parent: None,
            head: [0.0; 3],
            tail: [0.0, 1.0, 0.0],
        });
        imported.materials.push(studio_geometry::Material::steel());
        let mut sword = studio_geometry::make_sword_mesh("Imported Sword");
        sword.id = "obj:weapon:sidecar_sword".into();
        imported.add_object(sword).unwrap();
        imported
            .bind_object_to_bone("obj:weapon:sidecar_sword", "bone:hand_r")
            .unwrap();
        imported.validate().unwrap();
        imported.write_atomic(&geom_path).unwrap();
        let reloaded = GeometryDocument::read(&geom_path).unwrap();
        assert_eq!(
            reloaded
                .object_bone_dependencies("obj:weapon:sidecar_sword")
                .unwrap(),
            vec!["bone:hand_r"]
        );
        let manifest: Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        assert_eq!(manifest["source"]["writable_back"], false);
        assert_eq!(manifest["source"]["sha256"], before_sha);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            before,
            "原 .humanoit 不得被修改"
        );
        assert_eq!(sha256_hex(&std::fs::read(&path).unwrap()), before_sha);
        // 二次只读打开确认归档仍完整、无新增/修改条目
        let again = HumanoitArchive::open(&path).unwrap();
        assert_eq!(again.summary.verified_assets, 5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_truncated_bad_crc_bad_asset_hash_and_missing_asset() {
        let path = lilia_path();
        let bytes = std::fs::read(&path).unwrap();
        let err = HumanoitArchive::from_bytes(&bytes[..bytes.len() / 2]).unwrap_err();
        assert!(
            err.code == "zip_format"
                || err.code == "zip_decompress"
                || err.code == "zip_size_mismatch",
            "{err:?}"
        );

        // 构造 STORED 最小 ZIP：bad asset hash
        fn stored_zip(entries: &[(&str, &[u8])], corrupt_crc: bool) -> Vec<u8> {
            let mut out = Vec::new();
            let mut cd = Vec::new();
            for (name, data) in entries {
                let off = out.len() as u32;
                let crc = crc32fast::hash(data) ^ if corrupt_crc { 1 } else { 0 };
                out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
                out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                out.extend_from_slice(&(crc).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(data.len() as u32).to_le_bytes());
                out.extend_from_slice(&(name.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(name.as_bytes());
                out.extend_from_slice(data);
                cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
                cd.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                cd.extend_from_slice(&(crc).to_le_bytes());
                cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
                cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
                cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
                cd.extend_from_slice(&0u16.to_le_bytes());
                cd.extend_from_slice(&0u16.to_le_bytes());
                cd.extend_from_slice(&0u16.to_le_bytes());
                cd.extend_from_slice(&0u16.to_le_bytes());
                cd.extend_from_slice(&0u32.to_le_bytes());
                cd.extend_from_slice(&off.to_le_bytes());
                cd.extend_from_slice(name.as_bytes());
            }
            let cd_off = out.len() as u32;
            let cd_size = cd.len() as u32;
            let count = entries.len() as u16;
            out.extend_from_slice(&cd);
            out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
            out.extend_from_slice(&[0, 0, 0, 0]);
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&count.to_le_bytes());
            out.extend_from_slice(&cd_size.to_le_bytes());
            out.extend_from_slice(&cd_off.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out
        }
        let bad_name = "0".repeat(64);
        let asset_entry = format!("assets/{bad_name}");
        let proj = br#"{"version":3,"name":"t","attachments":{"front":{"id":"0000000000000000000000000000000000000000000000000000000000000000"}}}"#;
        let wardrobe = br#"{"items":[]}"#;
        let zip_bad_hash = stored_zip(
            &[
                ("project.json", proj),
                ("wardrobe.json", wardrobe),
                (asset_entry.as_str(), b"x"),
            ],
            false,
        );
        let err = HumanoitArchive::from_bytes(&zip_bad_hash).unwrap_err();
        assert_eq!(err.code, "asset_hash_mismatch", "{err:?}");

        let zip_bad_crc = stored_zip(&[("project.json", proj), ("wardrobe.json", wardrobe)], true);
        let err = HumanoitArchive::from_bytes(&zip_bad_crc).unwrap_err();
        assert_eq!(err.code, "zip_crc_mismatch", "{err:?}");

        let zip_missing_asset = stored_zip(
            &[("project.json", proj), ("wardrobe.json", wardrobe)],
            false,
        );
        let err = HumanoitArchive::from_bytes(&zip_missing_asset).unwrap_err();
        assert_eq!(err.code, "asset_missing", "{err:?}");
    }
}
