//! 抓帧结果与配套 JSON 元数据。
//!
//! 命令通道只返回 PNG 文件位置与元数据文件位置；帧字节（含 Base64）
//! 不在命令通道传输。相机临时切换后由工作进程恢复原位。

use serde::{Deserialize, Serialize};

use crate::enums::RenderBackend;
use crate::ids::{ProjectVersion, TargetObjectId};

/// 三维点位（米，不含角色离地高度）。
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraPoint {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// 相机规格。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CameraSpec {
    /// 视角或命名机位：front / side / back / face / top，或页面内相机名。
    pub view: String,
    /// 视场角（度，如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fov_degrees: Option<f64>,
    /// 相机位置（米，如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<CameraPoint>,
    /// 观察目标（米，如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<CameraPoint>,
}

/// 与 PNG 配套写入的 JSON 元数据（随图片同目录留存）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureMetadata {
    pub session_id: String,
    /// 抓帧时的会话代次。
    pub generation: u32,
    /// 抓帧对应的动作帧号（如可取得）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_frame: Option<u64>,
    pub camera: CameraSpec,
    pub width: u32,
    pub height: u32,
    /// 图像格式；M1 固定 `"png"`。
    pub format: String,
    pub render_backend: RenderBackend,
    /// 物理采样时间（UTC RFC3339）。
    pub physics_sample_time: String,
    /// 抓图时的工程版本；抓图结果通过它 + 文件摘要定位到确定工程版本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_version: Option<ProjectVersion>,
    /// 本帧关联的目标对象 ID（M1 仅记录，不实现对象级过滤 / 写入）。
    #[serde(default)]
    pub target_object_ids: Vec<TargetObjectId>,
    /// PNG 文件字节的 SHA-256（小写十六进制）。
    pub file_sha256: String,
    /// PNG 字节数。
    pub bytes: u64,
}

/// 抓帧结果：文件位置 + 元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaptureImage {
    /// PNG 文件路径（服务端运行目录内）。
    pub png_path: String,
    /// 配套 JSON 元数据文件路径。
    pub metadata_path: String,
    pub width: u32,
    pub height: u32,
    /// PNG 文件 SHA-256（小写十六进制）。
    pub sha256: String,
    pub metadata: CaptureMetadata,
}
