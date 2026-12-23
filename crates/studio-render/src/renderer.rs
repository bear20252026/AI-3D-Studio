//! wgpu 无头离屏渲染器。
//!
//! - [`Renderer::new_headless`] 请求 adapter / device；环境无可用 adapter 时
//!   返回 [`RenderError::NoAdapter`]，不会伪造渲染成功。
//! - [`Renderer::render_scene`] 把 [`SceneRenderData`] 渲染到离屏纹理并回读为
//!   [`RgbaImage`]（wgpu headless；窗口化表面由后续接入层在平台侧创建）。
//! - 本帧管线：CPU 侧程序化环境漫反射辐照度卷积 → 辐照度贴图；主光方向光
//!   shadow map（R32Float 深度 + 3×3 PCF）；主网格 PBR 按真实表面类别分支。
//!
//! 核心 crate 不做任何目标平台分支；后端选择交给 wgpu 实例描述符。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use image::RgbaImage;
use wgpu::util::DeviceExt;

use crate::env::EnvironmentLighting;
use crate::math::{Aabb, Mat4, Vec3};
use crate::types::{Camera, PbrMaterial, RenderMesh, SceneRenderData, ShadingMode};

/// Shadow map 边长（纹素）。
const SHADOW_SIZE: u32 = 512;
/// Shadow map 深度格式（深度贴图 + 比较采样器 PCF）。
const SHADOW_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// 漫反射辐照度卷积贴图尺寸（等距柱状投影）。
const IRRADIANCE_WIDTH: u32 = 64;
const IRRADIANCE_HEIGHT: u32 = 32;
/// 辐照度卷积的半球采样方向数。
const IRRADIANCE_SAMPLES: usize = 16;

/// wgpu adapter / device 初始化结果摘要（报告与 UI 桥接使用）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdapterInfo {
    pub name: String,
    pub backend: String,
    pub device_type: String,
    pub driver: String,
    /// 推断为软件/回退 adapter（llvmpipe / swrast / warp / Cpu 设备类型）。
    pub is_fallback: bool,
}

impl From<wgpu::AdapterInfo> for AdapterInfo {
    fn from(info: wgpu::AdapterInfo) -> Self {
        let ty = format!("{:?}", info.device_type);
        let name = info.name.clone();
        let lower = name.to_lowercase();
        let is_fallback = info.device_type == wgpu::DeviceType::Cpu
            || lower.contains("llvmpipe")
            || lower.contains("swrast")
            || lower.contains("warp")
            || lower.contains("software");
        Self {
            name,
            backend: format!("{:?}", info.backend),
            device_type: ty,
            driver: info.driver,
            is_fallback,
        }
    }
}

/// 渲染初始化 / 执行错误。
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// 环境中没有匹配的 GPU adapter（软件回退也不可用）。
    #[error("未找到可用 GPU adapter（请求后端 {backend}）：{reason}")]
    NoAdapter { backend: String, reason: String },
    #[error("请求 wgpu device 失败: {0}")]
    DeviceRequest(String),
    #[error("shader 模块创建失败: {0}")]
    Shader(String),
    #[error("场景数据非法: {0}")]
    Data(#[from] crate::types::RenderDataError),
    #[error("渲染资源 / 回读失败: {0}")]
    Io(String),
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view: [f32; 16],
    proj: [f32; 16],
    view_pos: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SceneUniform {
    mode: i32,
    exposure: f32,
    ambient: f32,
    pad0: f32,
    key_dir: [f32; 4],
    key_color: [f32; 4],
    fill_dir: [f32; 4],
    fill_color: [f32; 4],
    rim_dir: [f32; 4],
    rim_color: [f32; 4],
    background: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MaterialUniform {
    base_color: [f32; 4],
    // x metallic, y roughness, z double_sided, w surface kind
    params: [f32; 4],
    // xyz emissive rgb, w heat_scale
    emissive: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowIblUniform {
    light_vp: [f32; 16],
    shadow_texel: [f32; 2],
    bias: f32,
    shadow_enabled: i32,
    irradiance_size: [f32; 2],
    pad: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ShadowCameraUniform {
    light_vp: [f32; 16],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GpuVertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    tangent: [f32; 3],
    joints: [u32; 4],
    weights: [f32; 4],
    heat: f32,
}

const GPU_VERTEX_STRIDE: wgpu::BufferAddress = 80;

fn mesh_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: GPU_VERTEX_STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 0,
                shader_location: 0,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 12,
                shader_location: 1,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 24,
                shader_location: 2,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x3,
                offset: 32,
                shader_location: 3,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32x4,
                offset: 44,
                shader_location: 4,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x4,
                offset: 60,
                shader_location: 5,
            },
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32,
                offset: 76,
                shader_location: 6,
            },
        ],
    }
}

/// Shadow pass 只读取位置属性， stride 与主网格一致。
fn shadow_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: GPU_VERTEX_STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        }],
    }
}

fn line_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: GPU_VERTEX_STRIDE,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &[wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        }],
    }
}

fn uniform_bgl_entry(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn texture_bgl_entry(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_bgl_entry(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn depth_texture_bgl_entry(binding: u32, stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Depth,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn comparison_sampler_bgl_entry(
    binding: u32,
    stages: wgpu::ShaderStages,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: stages,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
        count: None,
    }
}

fn gpu_vertices(mesh: &RenderMesh) -> Vec<GpuVertex> {
    mesh.vertices
        .iter()
        .map(|v| GpuVertex {
            position: v.position,
            normal: v.normal,
            uv: v.uv,
            tangent: v.tangent,
            joints: v.joints,
            weights: v.weights,
            heat: v.heat,
        })
        .collect()
}

/// 等距柱状方向（球面均匀采样的黄金螺旋方向）。
fn convolution_dirs(count: usize) -> Vec<[f32; 3]> {
    let golden = std::f32::consts::PI * (3.0 - 5.0_f32.sqrt());
    (0..count)
        .map(|i| {
            let y = 1.0 - (i as f32 / count.saturating_sub(1).max(1) as f32) * 2.0;
            let r = (1.0 - y * y).max(0.0).sqrt();
            let theta = golden * i as f32;
            [theta.cos() * r, y, theta.sin() * r]
        })
        .collect()
}

/// CPU 侧对程序化环境做漫反射辐照度离散卷积，生成等距柱状辐照度贴图。
///
/// 每个纹素法线方向在半球采样方向上按 `max(N·L, 0)` 加权平均环境辐射度；
/// 不加载外部 HDRI，也未做镜面预滤波 mip 链（见报告边界说明）。
fn build_irradiance_pixels(env: &EnvironmentLighting) -> Vec<u8> {
    let dirs = convolution_dirs(IRRADIANCE_SAMPLES);
    let mut pixels = vec![0u8; (IRRADIANCE_WIDTH * IRRADIANCE_HEIGHT * 4) as usize];
    for row in 0..IRRADIANCE_HEIGHT {
        let v = (row as f32 + 0.5) / IRRADIANCE_HEIGHT as f32;
        let phi = v * std::f32::consts::PI;
        for col in 0..IRRADIANCE_WIDTH {
            let u = (col as f32 + 0.5) / IRRADIANCE_WIDTH as f32;
            let theta = u * 2.0 * std::f32::consts::PI - std::f32::consts::PI;
            let n = [phi.sin() * theta.cos(), phi.cos(), phi.sin() * theta.sin()];
            let n = Vec3::from_array(n).normalize();
            let mut acc = [0.0f32; 3];
            let mut weight = 0.0f32;
            for s in &dirs {
                let w = n.dot(Vec3::from_array(*s)).max(0.0);
                if w > 1e-6 {
                    let c = env.radiance(*s);
                    acc[0] += c[0] * w;
                    acc[1] += c[1] * w;
                    acc[2] += c[2] * w;
                    weight += w;
                }
            }
            if weight > 1e-6 {
                acc[0] /= weight;
                acc[1] /= weight;
                acc[2] /= weight;
            }
            let base = ((row * IRRADIANCE_WIDTH + col) * 4) as usize;
            pixels[base] = (acc[0].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[base + 1] = (acc[1].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[base + 2] = (acc[2].clamp(0.0, 1.0) * 255.0) as u8;
            pixels[base + 3] = 255;
        }
    }
    pixels
}

fn create_irradiance_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    env: &EnvironmentLighting,
) -> (wgpu::Texture, wgpu::Sampler) {
    let pixels = build_irradiance_pixels(env);
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("irradiance-map"),
        size: wgpu::Extent3d {
            width: IRRADIANCE_WIDTH,
            height: IRRADIANCE_HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(IRRADIANCE_WIDTH * 4),
            rows_per_image: Some(IRRADIANCE_HEIGHT),
        },
        wgpu::Extent3d {
            width: IRRADIANCE_WIDTH,
            height: IRRADIANCE_HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (tex, sampler)
}

/// 1×1 占位纹理（阴影 / 辐照度资源不可用时绑定，避免空绑定）。
fn create_dummy_texture(device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("dummy-map"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// 比较采样器占位（与阴影贴图布局绑定类型匹配）。
fn comparison_dummy_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        compare: Some(wgpu::CompareFunction::Less),
        ..Default::default()
    })
}

/// 由场景包围盒与主光方向计算阴影相机（正交，覆盖包围盒）。
fn light_frustum(aabb: &Aabb, light_dir: [f32; 3]) -> (Mat4, Mat4) {
    let center = aabb.center();
    let extent = aabb.max.sub(aabb.min);
    let radius = (extent.x * extent.x + extent.y * extent.y + extent.z * extent.z)
        .sqrt()
        .max(0.1);
    let dir = Vec3::from_array(light_dir).normalize();
    let eye = center.sub(dir.scale(radius * 2.5 + 0.5));
    let up = if dir.y.abs() > 0.98 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let view = Mat4::look_at(eye, center, Vec3::from_array(up));
    let half = radius * 1.1 + 0.1;
    let proj = Mat4::ortho(-half, half, -half, half, 0.05, radius * 5.0 + 2.0);
    (view, proj)
}

/// 无头离屏渲染器：持有 device / queue 与已编译管线缓存。
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    adapter_info: AdapterInfo,
    mesh_pipelines: HashMap<(i32, u32), wgpu::RenderPipeline>,
    line_pipeline: Option<wgpu::RenderPipeline>,
    shadow_pipeline: Option<wgpu::RenderPipeline>,
}

impl Renderer {
    /// 创建无头渲染器（不依赖窗口表面）。
    ///
    /// 优先请求软件回退 adapter；若实例后端枚举不到任何 adapter，返回
    /// [`RenderError::NoAdapter`]，调用方必须据此区分“未实际渲染”与渲染失败。
    pub fn new_headless() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            backend_options: Default::default(),
            display: None,
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: true,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .map_err(|e| RenderError::NoAdapter {
            backend: "all".to_string(),
            reason: e.to_string(),
        })?;
        let adapter_info: AdapterInfo = adapter.get_info().into();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("studio-render-headless"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            experimental_features: Default::default(),
            memory_hints: Default::default(),
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| RenderError::DeviceRequest(e.to_string()))?;
        Ok(Self {
            device,
            queue,
            adapter_info,
            mesh_pipelines: HashMap::new(),
            line_pipeline: None,
            shadow_pipeline: None,
        })
    }

    /// 仅探测 adapter / device 是否可用（不创建渲染管线），供环境报告使用。
    pub fn probe_headless() -> Result<AdapterInfo, RenderError> {
        let renderer = Self::new_headless()?;
        Ok(renderer.adapter_info.clone())
    }

    pub fn adapter_info(&self) -> &AdapterInfo {
        &self.adapter_info
    }

    fn mesh_pipeline<'a>(
        device: &wgpu::Device,
        cache: &'a mut HashMap<(i32, u32), wgpu::RenderPipeline>,
        mode: ShadingMode,
        samples: u32,
        format: wgpu::TextureFormat,
    ) -> Result<&'a wgpu::RenderPipeline, RenderError> {
        let key = (mode as i32, samples);
        if cache.contains_key(&key) {
            return Ok(cache.get(&key).unwrap());
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/mesh.wgsl"
            ))),
        });
        let camera_scene_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh-group-0"),
            entries: &[
                uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT),
                uniform_bgl_entry(1, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh-group-1"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::FRAGMENT)],
        });
        let shadow_ibl_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh-group-2"),
            entries: &[
                uniform_bgl_entry(0, wgpu::ShaderStages::FRAGMENT),
                depth_texture_bgl_entry(1, wgpu::ShaderStages::FRAGMENT),
                comparison_sampler_bgl_entry(2, wgpu::ShaderStages::FRAGMENT),
                texture_bgl_entry(3, wgpu::ShaderStages::FRAGMENT),
                sampler_bgl_entry(4, wgpu::ShaderStages::FRAGMENT),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh-layout"),
            bind_group_layouts: &[
                Some(&camera_scene_bgl),
                Some(&material_bgl),
                Some(&shadow_ibl_bgl),
            ],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mesh-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(mesh_vertex_layout())],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        cache.insert(key, pipeline);
        Ok(cache.get(&key).unwrap())
    }

    fn shadow_pipeline<'a>(
        device: &'a wgpu::Device,
        cache: &'a mut Option<wgpu::RenderPipeline>,
    ) -> Result<&'a wgpu::RenderPipeline, RenderError> {
        if cache.is_some() {
            return Ok(cache.as_ref().unwrap());
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("shadow.wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/shadow.wgsl"
            ))),
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("shadow-group-0"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::VERTEX)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("shadow-layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("shadow-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(shadow_vertex_layout())],
            },
            fragment: None,
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: SHADOW_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        *cache = Some(pipeline);
        Ok(cache.as_ref().unwrap())
    }

    fn line_pipeline<'a>(
        device: &wgpu::Device,
        cache: &'a mut Option<wgpu::RenderPipeline>,
        format: wgpu::TextureFormat,
    ) -> Result<&'a wgpu::RenderPipeline, RenderError> {
        if cache.is_some() {
            return Ok(cache.as_ref().unwrap());
        }
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("line.wgsl"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "shaders/line.wgsl"
            ))),
        });
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("line-group-0"),
            entries: &[uniform_bgl_entry(
                0,
                wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
            )],
        });
        let material_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("line-group-1"),
            entries: &[uniform_bgl_entry(0, wgpu::ShaderStages::FRAGMENT)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("line-layout"),
            bind_group_layouts: &[Some(&camera_bgl), Some(&material_bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("line-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[Some(line_vertex_layout())],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: 1,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        *cache = Some(pipeline);
        Ok(cache.as_ref().unwrap())
    }

    /// 上传单个网格的顶点 / 索引缓冲。
    fn upload_mesh(device: &wgpu::Device, mesh: &RenderMesh) -> (wgpu::Buffer, wgpu::Buffer, u32) {
        let verts = gpu_vertices(mesh);
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh-vertices"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mesh-indices"),
            contents: bytemuck::cast_slice(&mesh.indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        (vertex_buffer, index_buffer, mesh.indices.len() as u32)
    }

    /// 渲染场景到离屏纹理并回读为 RGBA8 图像。
    pub fn render_scene(
        &mut self,
        scene: &SceneRenderData,
        width: u32,
        height: u32,
    ) -> Result<RgbaImage, RenderError> {
        scene.validate()?;
        let Self {
            device,
            queue,
            adapter_info: _,
            mesh_pipelines,
            line_pipeline,
            shadow_pipeline,
        } = self;
        let width = width.max(1);
        let height = height.max(1);
        let aspect = width as f32 / height as f32;

        let camera: Camera = scene.camera;
        let eye = Vec3::from_array(camera.position);
        let view = Mat4::look_at(
            eye,
            Vec3::from_array(camera.target),
            Vec3::from_array(camera.up),
        );
        let proj = Mat4::perspective(camera.fov_y, aspect, camera.near, camera.far);
        let env = EnvironmentLighting::from_preset(scene.environment);

        let mut aabb: Option<Aabb> = None;
        for mesh in &scene.meshes {
            let Some(b) = mesh.aabb() else {
                continue;
            };
            aabb = Some(match aabb {
                Some(a) => Aabb {
                    min: Vec3::new(
                        a.min.x.min(b.min.x),
                        a.min.y.min(b.min.y),
                        a.min.z.min(b.min.z),
                    ),
                    max: Vec3::new(
                        a.max.x.max(b.max.x),
                        a.max.y.max(b.max.y),
                        a.max.z.max(b.max.z),
                    ),
                },
                None => b,
            });
        }

        let camera_uniform = CameraUniform {
            view: view.0,
            proj: proj.0,
            view_pos: [eye.x, eye.y, eye.z, 1.0],
        };
        let scene_uniform = SceneUniform {
            mode: scene.mode as i32,
            exposure: scene.exposure,
            ambient: env.ambient,
            pad0: 0.0,
            key_dir: [env.key_dir[0], env.key_dir[1], env.key_dir[2], 0.0],
            key_color: [env.key_color[0], env.key_color[1], env.key_color[2], 1.0],
            fill_dir: [env.fill_dir[0], env.fill_dir[1], env.fill_dir[2], 0.0],
            fill_color: [env.fill_color[0], env.fill_color[1], env.fill_color[2], 1.0],
            rim_dir: [env.rim_dir[0], env.rim_dir[1], env.rim_dir[2], 0.0],
            rim_color: [env.rim_color[0], env.rim_color[1], env.rim_color[2], 1.0],
            background: scene.background,
        };

        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let samples = scene.msaa_samples;

        // 辐照度卷积贴图（程序化环境，CPU 侧离散卷积）。
        let (irr_texture, irr_sampler) = create_irradiance_texture(device, queue, &env);

        // Shadow map：主光正交深度贴图（比较采样器 PCF）；无包围盒或仅环境光时关闭。
        let shadow_enabled =
            scene.environment != crate::types::EnvironmentPreset::None && aabb.is_some();
        let (shadow_texture, shadow_view, shadow_sampler, light_vp) = match (shadow_enabled, &aabb)
        {
            (true, Some(aabb)) => {
                let (light_view, light_proj) = light_frustum(aabb, env.key_dir);
                let vp = Mat4::mul(&light_proj, &light_view);
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("shadow-map"),
                    size: wgpu::Extent3d {
                        width: SHADOW_SIZE,
                        height: SHADOW_SIZE,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: SHADOW_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                });
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
                    address_mode_u: wgpu::AddressMode::ClampToEdge,
                    address_mode_v: wgpu::AddressMode::ClampToEdge,
                    mag_filter: wgpu::FilterMode::Linear,
                    min_filter: wgpu::FilterMode::Linear,
                    compare: Some(wgpu::CompareFunction::Less),
                    ..Default::default()
                });
                (tex, view, sampler, vp.0)
            }
            _ => {
                let dummy = create_dummy_texture(device, SHADOW_FORMAT);
                let view = dummy.create_view(&wgpu::TextureViewDescriptor::default());
                (
                    dummy,
                    view,
                    comparison_dummy_sampler(device),
                    Mat4::identity().0,
                )
            }
        };

        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

        let msaa_view = if samples > 1 {
            let msaa = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("render-msaa"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            Some(msaa.create_view(&wgpu::TextureViewDescriptor::default()))
        } else {
            None
        };

        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("render-depth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());

        let clear = wgpu::Color {
            r: scene.background[0] as f64,
            g: scene.background[1] as f64,
            b: scene.background[2] as f64,
            a: scene.background[3] as f64,
        };

        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("camera-uniform"),
            contents: bytemuck::bytes_of(&camera_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let scene_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("scene-uniform"),
            contents: bytemuck::bytes_of(&scene_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let shadow_ibl_uniform = ShadowIblUniform {
            light_vp,
            shadow_texel: [1.0 / SHADOW_SIZE as f32, 1.0 / SHADOW_SIZE as f32],
            bias: 0.0008,
            shadow_enabled: i32::from(shadow_enabled),
            irradiance_size: [IRRADIANCE_WIDTH as f32, IRRADIANCE_HEIGHT as f32],
            pad: [0.0, 0.0],
        };
        let shadow_ibl_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("shadow-ibl-uniform"),
            contents: bytemuck::bytes_of(&shadow_ibl_uniform),
            usage: wgpu::BufferUsages::UNIFORM,
        });

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("render-encoder"),
        });

        // 第一遍：主光 shadow map（若启用）。
        if shadow_enabled {
            let shadow_camera = ShadowCameraUniform { light_vp };
            let shadow_camera_buffer =
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("shadow-camera-uniform"),
                    contents: bytemuck::bytes_of(&shadow_camera),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let shadow_pipe = Self::shadow_pipeline(device, shadow_pipeline)?;
            let shadow_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("shadow-bind-group-0"),
                layout: &shadow_pipe.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &shadow_camera_buffer,
                        offset: 0,
                        size: None,
                    }),
                }],
            });
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("shadow-pass"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &shadow_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(shadow_pipe);
                pass.set_bind_group(0, &shadow_bg, &[]);
                for mesh in &scene.meshes {
                    let (vb, ib, count) = Self::upload_mesh(device, mesh);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..count, 0, 0..1);
                }
            }
        }

        let color_attachment = wgpu::RenderPassColorAttachment {
            view: msaa_view.as_ref().unwrap_or(&target_view),
            resolve_target: msaa_view.is_some().then_some(&target_view),
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        };
        let depth_attachment = wgpu::RenderPassDepthStencilAttachment {
            view: &depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        };

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render-pass"),
                color_attachments: &[Some(color_attachment)],
                depth_stencil_attachment: Some(depth_attachment),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            let use_lines = scene.mode == ShadingMode::Wireframe;
            let pipeline = if use_lines {
                Self::line_pipeline(device, line_pipeline, format)?
            } else {
                Self::mesh_pipeline(device, mesh_pipelines, scene.mode, samples, format)?
            };
            pass.set_pipeline(pipeline);

            let bg0 = if use_lines {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bind-group-0"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &camera_buffer,
                            offset: 0,
                            size: None,
                        }),
                    }],
                })
            } else {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bind-group-0"),
                    layout: &pipeline.get_bind_group_layout(0),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &camera_buffer,
                                offset: 0,
                                size: None,
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &scene_buffer,
                                offset: 0,
                                size: None,
                            }),
                        },
                    ],
                })
            };
            pass.set_bind_group(0, &bg0, &[]);

            let bg2 = if use_lines {
                None
            } else {
                let shadow_view =
                    shadow_texture.create_view(&wgpu::TextureViewDescriptor::default());
                let irr_view = irr_texture.create_view(&wgpu::TextureViewDescriptor::default());
                Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bind-group-2"),
                    layout: &pipeline.get_bind_group_layout(2),
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                buffer: &shadow_ibl_buffer,
                                offset: 0,
                                size: None,
                            }),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&shadow_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: wgpu::BindingResource::Sampler(&shadow_sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: wgpu::BindingResource::TextureView(&irr_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: wgpu::BindingResource::Sampler(&irr_sampler),
                        },
                    ],
                }))
            };
            if let Some(bg2) = &bg2 {
                pass.set_bind_group(2, bg2, &[]);
            }

            for mesh in &scene.meshes {
                let material = mesh.material.clamped();
                let material_uniform = MaterialUniform {
                    base_color: material.base_color,
                    params: [
                        material.metallic,
                        material.roughness,
                        if material.double_sided { 1.0 } else { 0.0 },
                        material.surface.as_u8() as f32,
                    ],
                    emissive: [
                        material.emissive[0],
                        material.emissive[1],
                        material.emissive[2],
                        1.0,
                    ],
                };
                let material_buffer =
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("mesh-material"),
                        contents: bytemuck::bytes_of(&material_uniform),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                let bg1 = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("bind-group-1"),
                    layout: &pipeline.get_bind_group_layout(1),
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: &material_buffer,
                            offset: 0,
                            size: None,
                        }),
                    }],
                });
                pass.set_bind_group(1, &bg1, &[]);

                let (vb, ib, count) = Self::upload_mesh(device, mesh);
                pass.set_vertex_buffer(0, vb.slice(..));

                if use_lines {
                    let edges = mesh.wireframe_edges();
                    let line_indices: Vec<u32> = edges.iter().flat_map(|e| [e[0], e[1]]).collect();
                    let index_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("line-indices"),
                            contents: bytemuck::cast_slice(&line_indices),
                            usage: wgpu::BufferUsages::INDEX,
                        });
                    pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..line_indices.len() as u32, 0, 0..1);
                } else {
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..count, 0, 0..1);
                }
            }
        }

        queue.submit(Some(encoder.finish()));

        // 回读：行步长按 256 字节对齐。
        let padded_stride = (width * 4).div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback-buffer"),
            size: (padded_stride * height) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        {
            let mut copy_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("copy-encoder"),
            });
            copy_encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_stride),
                        rows_per_image: Some(height),
                    },
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(copy_encoder.finish()));
        }

        let mapped = Arc::new(std::sync::Mutex::new(
            None::<Result<(), wgpu::BufferAsyncError>>,
        ));
        let mapped_cb = mapped.clone();
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                *mapped_cb.lock().unwrap() = Some(result);
            });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Io(e.to_string()))?;
        {
            let guard = mapped.lock().unwrap();
            match guard.as_ref() {
                Some(Ok(())) => {}
                Some(Err(e)) => return Err(RenderError::Io(e.to_string())),
                None => return Err(RenderError::Io("回读回调未触发".to_string())),
            }
        }

        let view = readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| RenderError::Io(e.to_string()))?;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for row in 0..height as usize {
            let src = row * padded_stride as usize;
            let dst = row * width as usize * 4;
            rgba[dst..dst + width as usize * 4]
                .copy_from_slice(&view[src..src + width as usize * 4]);
        }
        drop(view);
        readback.unmap();

        RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| RenderError::Io("RGBA 图像构造失败".to_string()))
    }
}

/// 无头离屏 PNG 渲染结果（路径、尺寸与字节数）。
#[derive(Debug, Clone)]
pub struct PngRenderOutput {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
}

impl Renderer {
    /// 渲染场景并把离屏图像编码为 PNG 落盘。
    pub fn render_scene_png(
        &mut self,
        scene: &SceneRenderData,
        width: u32,
        height: u32,
        path: &std::path::Path,
    ) -> Result<PngRenderOutput, RenderError> {
        let img = self.render_scene(scene, width, height)?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| RenderError::Io(e.to_string()))?;
            }
        }
        img.save(path).map_err(|e| RenderError::Io(e.to_string()))?;
        let bytes = std::fs::metadata(path)
            .map_err(|e| RenderError::Io(e.to_string()))?
            .len();
        Ok(PngRenderOutput {
            path: path.to_path_buf(),
            width: img.width(),
            height: img.height(),
            bytes,
        })
    }
}

/// 占位材质便捷构造（桥接 / 测试使用）。
pub fn placeholder_material() -> PbrMaterial {
    PbrMaterial::default()
}
