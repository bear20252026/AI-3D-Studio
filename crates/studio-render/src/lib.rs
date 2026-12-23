#![allow(clippy::should_implement_trait)]
//! Phase 2 渲染核心 `studio-render`。
//!
//! 目标：
//! - 提供窗口与无头离屏两套渲染基础（Phase 2 落地无头离屏 + 可复用管线）；
//! - 单一 WGSL shader 语言（不维护 GLSL / HLSL / MSL 派生）；
//! - PBR metallic-roughness + skin/hair shading 近似 + 程序化 IBL 环境 +
//!   ACES 色调映射 + MSAA + 软阴影近似；
//! - 四种 shading 模式：Studio PBR / Clay Matcap / Wireframe / Cloth Collision Heatmap；
//! - 核心 crate 平台无关：不引入目标 OS 分支，后端差异由 wgpu 实例描述符吸收。
//!
//! 与 `studio-scene` / `studio-geometry` 解耦：场景通过 [`SceneRenderData`] /
//! [`RenderMesh`] 传入，后续接入层负责把既有网格转换为本 crate 类型。
//!
//! 无 GPU 环境：[`Renderer::new_headless`] 在枚举不到 adapter 时返回
//! [`RenderError::NoAdapter`]，调用方必须据此区分“未实际渲染”与渲染失败，
//! 本 crate 不会伪造渲染成功。

pub mod env;
pub mod math;
pub mod renderer;
pub mod types;

pub use env::EnvironmentLighting;
pub use renderer::{AdapterInfo, PngRenderOutput, RenderError, Renderer};
pub use types::{
    Camera, EnvironmentPreset, PbrMaterial, RenderMesh, RenderVertex, SceneRenderData, ShadingMode,
    SurfaceKind,
};

/// 当前 crate 实现的 shading 模式数量（与 [`ShadingMode::all`] 对齐）。
pub const SHADING_MODE_COUNT: usize = 4;
