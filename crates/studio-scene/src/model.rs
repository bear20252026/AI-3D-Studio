//! 跨加载器复用的场景文档模型（供后续 `studio-render` / `studio-viewer` / `studio-commands` 直接使用）。
//!
//! 模型刻意保持纯数据 + Serde 可序列化：不持有渲染上下文、不绑定平台 API，core 内不出现
//! `#[cfg(target_os = ...)]` 之类平台分支。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// 当前 SceneDocument JSON 序列化版本；缓存键与缓存文件均绑定该版本，不兼容时整体失效。
pub const SCENE_SCHEMA_VERSION: u32 = 1;

/// 识别出的来源格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceFormat {
    Humanoit,
    Glb,
    Gltf,
    Usda,
    Usdc,
    Usdz,
    Blend,
    Unknown,
}

impl SourceFormat {
    /// 按扩展名判定；大小写不敏感。
    pub fn from_path(path: &std::path::Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "humanoit" => Self::Humanoit,
            "glb" => Self::Glb,
            "gltf" => Self::Gltf,
            "usda" | "usd" => Self::Usda,
            "usdc" => Self::Usdc,
            "usdz" => Self::Usdz,
            "blend" => Self::Blend,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Humanoit => "humanoit",
            Self::Glb => "glb",
            Self::Gltf => "gltf",
            Self::Usda => "usda",
            Self::Usdc => "usdc",
            Self::Usdz => "usdz",
            Self::Blend => "blend",
            Self::Unknown => "unknown",
        }
    }
}

/// 来源文件的只读元数据（路径、格式、内容哈希、字节数）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSource {
    pub path: Option<PathBuf>,
    pub format: SourceFormat,
    /// 来源文件内容 SHA-256（hex）；内存构造时为空串。
    pub sha256: String,
    pub bytes: u64,
    pub loaded_at_utc: String,
}

/// 单个网格对象。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneMesh {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// 紧凑 XYZ 顶点坐标，长度 = 顶点数 × 3。
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    /// 紧凑 XYZ 法线；长度与 vertices 相同；为空表示来源未提供法线。
    pub normals: Vec<f32>,
    /// 紧凑 UV；长度 = 顶点数 × 2；为空表示来源未提供 UV。
    pub uvs: Vec<f32>,
    pub material: Option<String>,
    pub skin: Option<SceneSkin>,
    pub morph_target_ids: Vec<String>,
    /// 格式特定的额外属性（如 glTF 节点变换、原始材质参数），不进入核心渲染契约。
    pub extras: serde_json::Value,
}

impl SceneMesh {
    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / 3
    }
    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

/// 蒙皮绑定：每个顶点最多 4 个关节与权重。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSkin {
    /// 骨骼 ID 列表，顺序与 glTF JOINTS_0 语义一致。
    pub joints: Vec<String>,
    pub joint_indices: Vec<[u32; 4]>,
    pub weights: Vec<[f32; 4]>,
}

/// PBR 材质（金属-粗糙度工作流）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneMaterial {
    pub id: String,
    pub name: String,
    pub base_color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    pub opacity: f32,
    pub double_sided: bool,
    /// 来源 shader 名称（如 humanoit 的 `woven`、glTF 的 `pbrMetallicRoughness`）。
    pub shader: String,
    pub maps: SceneMaterialMaps,
}

/// 贴图引用；取值为 attachment id 或来源 URI（未解析时保留原样）。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SceneMaterialMaps {
    pub color: Option<String>,
    pub normal: Option<String>,
    pub roughness: Option<String>,
    pub occlusion: Option<String>,
    pub opacity: Option<String>,
}

/// 骨骼（局部姿态；head/tail 用于骨架可视化）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneBone {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub head: [f32; 3],
    pub tail: [f32; 3],
    /// 4×4 局部变换（列主序，与 glTF 一致）；缺失时为单位姿态。
    pub local_transform: Option<[[f32; 4]; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneSkeleton {
    pub name: String,
    pub bones: Vec<SceneBone>,
}

/// 形态目标（blendshape / morph target）顶点差量。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneMorphTarget {
    pub id: String,
    pub mesh_id: String,
    pub name: String,
    pub delta_positions: Vec<f32>,
    pub delta_normals: Vec<f32>,
    pub default_weight: f32,
}

/// 动画摘要；Phase 1 只保留结构计数与元数据，不烘焙曲线到场景模型。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneAnimation {
    pub name: String,
    pub channel_count: usize,
    pub sampler_count: usize,
    pub duration_ticks: Option<f64>,
    pub note: String,
}

/// 内嵌二进制附件（参考图、贴图等）；文件名/URI 即来源哈希。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneAttachment {
    pub id: String,
    pub kind: String,
    pub sha256: String,
    pub mime: String,
    pub bytes: Vec<u8>,
}

/// 适配器契约：明确来源归档/格式实际嵌入了哪些数据、哪些字段在本 Phase 未覆盖。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SceneContract {
    pub skeleton_embedded: bool,
    pub skin_weights_embedded: bool,
    pub morph_targets_embedded: bool,
    pub normals_embedded: bool,
    pub uvs_embedded: bool,
    pub textures_embedded: bool,
    pub animations_embedded: bool,
    /// 来源是否允许写回（绝大多数导入格式为只读）。
    pub writable_back: bool,
    pub notes: Vec<String>,
    pub unsupported: Vec<String>,
}

/// 加载阶段，用于 0–100% 分阶段进度回调。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LoadPhase {
    ReadSource,
    Verify,
    Parse,
    BuildMeshes,
    BindMaterials,
    CacheLookup,
    CacheStore,
    Finalize,
    Done,
}

impl LoadPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadSource => "read_source",
            Self::Verify => "verify",
            Self::Parse => "parse",
            Self::BuildMeshes => "build_meshes",
            Self::BindMaterials => "bind_materials",
            Self::CacheLookup => "cache_lookup",
            Self::CacheStore => "cache_store",
            Self::Finalize => "finalize",
            Self::Done => "done",
        }
    }
}

/// 一次进度更新：`percent` 取值 0–100，单调递增。
#[derive(Debug, Clone, PartialEq)]
pub struct LoadProgress {
    pub phase: LoadPhase,
    pub percent: u8,
    pub message: String,
}

impl LoadProgress {
    pub fn new(phase: LoadPhase, percent: u8, message: impl Into<String>) -> Self {
        Self {
            phase,
            percent: percent.clamp(0, 100),
            message: message.into(),
        }
    }
}

/// 缓存策略。
#[derive(Debug, Clone)]
pub struct CacheOptions {
    pub enabled: bool,
    /// 缓存目录；`None` 时使用平台临时目录下的 `.studio-cache`。
    pub cache_dir: Option<PathBuf>,
    /// 缓存 schema 版本；升级后旧缓存自动失效。
    pub schema_version: u32,
    /// 允许进入缓存的来源文件大小上限（字节），超限跳过缓存。
    pub max_source_bytes: u64,
}

impl Default for CacheOptions {
    fn default() -> Self {
        Self {
            enabled: true,
            cache_dir: None,
            schema_version: SCENE_SCHEMA_VERSION,
            max_source_bytes: 512 * 1024 * 1024,
        }
    }
}

/// 完整场景文档。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SceneDocument {
    pub schema_version: u32,
    pub source: SceneSource,
    pub meshes: Vec<SceneMesh>,
    pub materials: Vec<SceneMaterial>,
    pub skeleton: Option<SceneSkeleton>,
    pub morph_targets: Vec<SceneMorphTarget>,
    pub animations: Vec<SceneAnimation>,
    pub attachments: Vec<SceneAttachment>,
    pub contract: SceneContract,
}

impl SceneDocument {
    pub fn mesh_count(&self) -> usize {
        self.meshes.len()
    }
    pub fn vertex_count(&self) -> usize {
        self.meshes.iter().map(|m| m.vertex_count()).sum()
    }
    pub fn triangle_count(&self) -> usize {
        self.meshes.iter().map(|m| m.triangle_count()).sum()
    }
}
