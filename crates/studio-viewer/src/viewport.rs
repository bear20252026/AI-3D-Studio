//! 视口桥接：轨道相机（Blender / Maya 预设）、shading 模式、拖放入口、
//! axis gizmo、Frame Selected，以及到 `studio-render` 无头渲染的调用桥接。
//!
//! 本模块只持有 UI 状态与预览纹理；真实场景数据接入 `studio-scene` 后，
//! 由后续接入层把场景转换为 [`SceneRenderData`]。

use std::path::PathBuf;

use eframe::egui;
use studio_render::{PbrMaterial, RenderError, RenderMesh, Renderer, SceneRenderData, ShadingMode};

use crate::dock::{InspectorTab, Panel, StudioLayout};

/// 轨道操控预设（差异主要在拖拽方向约定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackPreset {
    #[default]
    Blender,
    Maya,
}

impl TrackPreset {
    pub fn label(self) -> &'static str {
        match self {
            TrackPreset::Blender => "Blender 轨道",
            TrackPreset::Maya => "Maya 轨道",
        }
    }

    pub fn all() -> &'static [TrackPreset] {
        &[TrackPreset::Blender, TrackPreset::Maya]
    }
}

/// 轨道相机：方位角 / 仰角 / 距离 / 目标点。
#[derive(Debug, Clone, Copy)]
pub struct OrbitCamera {
    pub azimuth: f32,
    pub elevation: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub preset: TrackPreset,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            azimuth: 0.6,
            elevation: 0.42,
            distance: 3.2,
            target: [0.0, 0.0, 0.0],
            preset: TrackPreset::Blender,
        }
    }
}

impl OrbitCamera {
    /// 拖拽轨道；dx/dy 为像素增量。
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        match self.preset {
            TrackPreset::Blender => {
                self.azimuth -= dx * 0.005;
                self.elevation = (self.elevation + dy * 0.005).clamp(-1.4, 1.4);
            }
            TrackPreset::Maya => {
                self.azimuth += dx * 0.005;
                self.elevation = (self.elevation - dy * 0.005).clamp(-1.4, 1.4);
            }
        }
    }

    /// 滚轮缩放。
    pub fn zoom(&mut self, delta: f32) {
        self.distance = (self.distance * (1.0 + delta * 0.001)).clamp(0.3, 50.0);
    }

    /// Frame Selected：目标回到原点，距离复位。
    pub fn frame_selected(&mut self) {
        self.target = [0.0, 0.0, 0.0];
        self.distance = 3.0;
    }

    /// 由球坐标推算视点位置。
    pub fn eye_position(&self) -> [f32; 3] {
        let x = self.distance * self.elevation.cos() * self.azimuth.cos();
        let y = self.distance * self.elevation.sin();
        let z = self.distance * self.elevation.cos() * self.azimuth.sin();
        [self.target[0] + x, self.target[1] + y, self.target[2] + z]
    }
}

/// 视口与无头渲染桥接状态。
pub struct ViewportBridge {
    pub camera: OrbitCamera,
    pub shading: ShadingMode,
    pub loaded_file: Option<PathBuf>,
    /// 最近一次 adapter 探测摘要（含“无 adapter”说明）。
    pub adapter_report: Option<String>,
    pub render_status: String,
    texture: Option<egui::TextureHandle>,
}

impl Default for ViewportBridge {
    fn default() -> Self {
        Self {
            camera: OrbitCamera::default(),
            shading: ShadingMode::StudioPbr,
            loaded_file: None,
            adapter_report: None,
            render_status: "尚未渲染预览".to_string(),
            texture: None,
        }
    }
}

impl ViewportBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// 读取拖放文件入口，仅接受 `.humanoit` / `.glb`。
    pub fn ingest_dropped(&mut self, ctx: &egui::Context, layout: &mut StudioLayout) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        for path in dropped {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default()
                .to_lowercase();
            if matches!(ext.as_str(), "humanoit" | "glb") {
                self.loaded_file = Some(path.clone());
                layout.push_log(format!("加载文件：{}", path.display()));
            } else {
                layout.push_log(format!("忽略不支持的文件类型：{}", path.display()));
            }
        }
    }

    fn preview_scene(&self) -> SceneRenderData {
        let mut mesh = RenderMesh::unit_cube("preview-cube", PbrMaterial::default());
        for v in &mut mesh.vertices {
            v.heat = 0.5;
        }
        let mut scene = SceneRenderData::default();
        scene.meshes.push(mesh);
        scene.mode = self.shading;
        scene.camera.position = self.camera.eye_position();
        scene.camera.target = self.camera.target;
        scene.msaa_samples = 4;
        scene
    }

    /// 调用 `studio-render` 无头渲染一张预览；无 adapter 时如实记录，不伪造成功。
    pub fn render_preview(&mut self, ctx: &egui::Context, layout: &mut StudioLayout) {
        let scene = self.preview_scene();
        match Renderer::new_headless() {
            Ok(mut renderer) => match renderer.render_scene(&scene, 320, 240) {
                Ok(img) => {
                    let (w, h) = (img.width(), img.height());
                    let rgba = img.into_raw();
                    let tex = ctx.load_texture(
                        "studio-preview",
                        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba),
                        egui::TextureOptions::LINEAR,
                    );
                    self.texture = Some(tex);
                    self.adapter_report = Some(format!("{:?}", renderer.adapter_info()));
                    self.render_status = format!("预览已渲染 {w}×{h}（{}）", self.shading.label());
                    layout.push_log(format!(
                        "渲染预览：{}，adapter={}",
                        self.shading.label(),
                        renderer.adapter_info().name
                    ));
                }
                Err(e) => {
                    self.render_status = format!("渲染失败: {e}");
                    layout.push_log(format!("渲染失败: {e}"));
                }
            },
            Err(RenderError::NoAdapter { .. }) => {
                self.adapter_report =
                    Some("无可用 GPU adapter（CPU-only 环境，软件回退亦不可用）".into());
                self.render_status = "未实际渲染：环境无 adapter".into();
                layout.push_log("无头渲染探测：无 adapter，跳过 GPU 渲染断言".to_string());
            }
            Err(e) => {
                self.render_status = format!("初始化失败: {e}");
                layout.push_log(format!("渲染初始化失败: {e}"));
            }
        }
    }

    /// 独立视口窗口：工具栏 + 画面区域。
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, layout: &mut StudioLayout) {
        self.toolbar(ui, ctx, layout);
        self.preview_area(ui, ctx, layout);
    }

    /// 视口工具栏（shading 切换 / 轨道预设 / Frame Selected / 渲染预览）。
    pub fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, layout: &mut StudioLayout) {
        self.ingest_dropped(ctx, layout);
        ui.horizontal(|ui| {
            ui.strong("视口");
            ui.separator();
            for mode in ShadingMode::all() {
                if ui
                    .selectable_label(self.shading == *mode, mode.label())
                    .clicked()
                {
                    self.shading = *mode;
                    layout.push_log(format!("切换 shading：{}", mode.label()));
                }
            }
            ui.separator();
            egui::ComboBox::from_id_salt("track-preset")
                .selected_text(self.camera.preset.label())
                .show_ui(ui, |ui| {
                    for preset in TrackPreset::all() {
                        if ui
                            .selectable_label(self.camera.preset == *preset, preset.label())
                            .clicked()
                        {
                            self.camera.preset = *preset;
                        }
                    }
                });
            if ui.button("Frame Selected").clicked() {
                self.camera.frame_selected();
                layout.push_log("Frame Selected：目标复位到原点".to_string());
            }
            if ui.button("渲染预览").clicked() {
                self.render_preview(ctx, layout);
            }
            ui.separator();
            ui.colored_label(egui::Color32::GRAY, &self.render_status);
        });
    }

    /// 画面区域（拖拽轨道、滚轮缩放、gizmo、预览纹理），可嵌入中央面板。
    pub fn preview_area(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        layout: &mut StudioLayout,
    ) {
        self.ingest_dropped(ctx, layout);

        let rect = ui.available_rect_before_wrap();
        let response = ui.interact(
            rect,
            egui::Id::unique("studio-viewport"),
            egui::Sense::drag(),
        );
        if response.dragged() {
            let delta = response.drag_delta();
            self.camera.orbit(delta.x, delta.y);
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            self.camera.zoom(scroll);
        }

        // 预览纹理或占位拖放区。
        if let Some(tex) = &self.texture {
            ui.add(
                egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                    .fit_to_fraction(egui::Vec2::splat(1.0)),
            );
        } else {
            ui.centered_and_justified(|ui| {
                ui.vertical_centered(|ui| {
                    ui.label("拖入 .humanoit / .glb 文件，或点击“渲染预览”");
                    ui.label(egui::RichText::new("（无头离屏预览，无窗口表面依赖）").weak());
                });
            });
        }

        Self::draw_gizmo(ui, rect);

        if let Some(report) = &self.adapter_report {
            ui.horizontal(|ui| {
                ui.colored_label(egui::Color32::GRAY, format!("adapter: {report}"));
            });
        }
    }

    /// 左下角坐标轴 gizmo（X 红 / Y 绿 / Z 蓝）。
    fn draw_gizmo(ui: &egui::Ui, rect: egui::Rect) {
        let painter = ui.painter();
        let origin = egui::pos2(rect.left() + 34.0, rect.bottom() - 34.0);
        let len = 22.0;
        let axes = [
            (egui::vec2(len, 0.0), egui::Color32::RED, "X"),
            (egui::vec2(0.0, -len), egui::Color32::GREEN, "Y"),
            (egui::vec2(len * 0.5, len * 0.5), egui::Color32::BLUE, "Z"),
        ];
        for (dir, color, label) in axes {
            let end = origin + dir;
            painter.line_segment([origin, end], egui::Stroke::new(2.0, color));
            painter.text(
                end + egui::vec2(4.0, -6.0),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(12.0),
                color,
            );
        }
    }

    /// 场景大纲（Outliner）面板内容。
    pub fn outliner_panel(&self, ui: &mut egui::Ui, layout: &StudioLayout) {
        ui.heading("场景大纲");
        ui.separator();
        if let Some(path) = &self.loaded_file {
            ui.label(format!("📄 {}", path.display()));
        } else {
            ui.label(egui::RichText::new("未加载文件").weak());
        }
        ui.label("▸ 预览立方体（占位）");
        if layout.outliner_detached {
            ui.label(egui::RichText::new("（已分离为独立窗口）").weak());
        }
    }

    /// Inspector 面板内容（材质 / 物理 / AI 页签）。
    pub fn inspector_panel(&mut self, ui: &mut egui::Ui, layout: &mut StudioLayout) {
        ui.heading("Inspector");
        ui.horizontal(|ui| {
            for tab in InspectorTab::all() {
                if ui
                    .selectable_label(layout.inspector_tab == *tab, tab.label())
                    .clicked()
                {
                    layout.inspector_tab = *tab;
                }
            }
        });
        ui.separator();
        match layout.inspector_tab {
            InspectorTab::Material => {
                ui.label(format!("Shading：{}", self.shading.label()));
                ui.label("基础色：占位（接入 studio-scene 后显示材质参数）");
                ui.label("Metallic / Roughness：只读占位");
            }
            InspectorTab::Physics => {
                ui.label("布料 / 碰撞参数：占位（后续接 studio-characters）");
                ui.label("接触步数、穿透残留压力：待接入");
            }
            InspectorTab::Ai => {
                for entry in layout.ai_log.iter().rev().take(12) {
                    ui.label(format!("· {entry}"));
                }
            }
        }
    }

    /// 时间轴 + AI 命令日志面板内容。
    pub fn timeline_panel(&self, ui: &mut egui::Ui, layout: &StudioLayout) {
        ui.horizontal(|ui| {
            ui.strong("时间轴");
            ui.add_enabled(
                false,
                egui::Slider::new(&mut 0.0f32, 0.0..=100.0).text("帧"),
            );
            ui.label(egui::RichText::new("（播放头占位）").weak());
        });
        ui.separator();
        ui.strong("AI 命令日志");
        egui::ScrollArea::vertical()
            .max_height(96.0)
            .show(ui, |ui| {
                if layout.ai_log.is_empty() {
                    ui.label(egui::RichText::new("暂无命令记录").weak());
                }
                for entry in layout.ai_log.iter().rev().take(40) {
                    ui.label(format!("· {entry}"));
                }
            });
    }

    /// 面板分离为独立 secondary viewport（状态保留，重开 <1s 恢复）。
    pub fn show_detached_windows(&mut self, ctx: &egui::Context, layout: &mut StudioLayout) {
        if layout.outliner_detached {
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("outliner"),
                egui::ViewportBuilder::default()
                    .with_title("场景大纲")
                    .with_inner_size(egui::Vec2::new(260.0, 420.0)),
                |ui, _class| self.outliner_panel(ui, layout),
            );
        }
        if layout.inspector_detached {
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("inspector"),
                egui::ViewportBuilder::default()
                    .with_title("Inspector")
                    .with_inner_size(egui::Vec2::new(300.0, 420.0)),
                |ui, _class| self.inspector_panel(ui, layout),
            );
        }
        if layout.timeline_detached {
            ctx.show_viewport_immediate(
                egui::ViewportId::from_hash_of("timeline"),
                egui::ViewportBuilder::default()
                    .with_title("时间轴 / AI 日志")
                    .with_inner_size(egui::Vec2::new(520.0, 220.0)),
                |ui, _class| self.timeline_panel(ui, layout),
            );
        }
    }
}

/// 供 app 层切换面板分离状态。
pub fn toggle_detached(layout: &mut StudioLayout, panel: Panel) {
    layout.toggle_detached(panel);
}
