//! 视口桥接与工作室面板：轨道相机、shading 模式、拖放加载，以及到
//! `studio-render` 无头渲染、`studio-scene` 场景文档、`studio-physics` 配置/三缓冲环的真实数据接入。
//!
//! 面板内容全部来自已加载的 [`SceneDocument`]、订阅快照 [`SessionSnapshot`] 或
//! 本窗口真实维护的配置 / 环形缓冲；后端未暴露的部分如实显示“尚无数据”，不写硬编码假值。

use std::path::{Path, PathBuf};

use eframe::egui;
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use studio_physics::{PhysicsConfig, TripleRing};
use studio_protocol::SessionSnapshot;
use studio_render::{Camera, RenderError, Renderer, SceneRenderData, ShadingMode};
use studio_scene::{CacheOptions, LoadProgress, SceneDocument};

use crate::scene_bridge;

use crate::dock::{CommandKind, InspectorTab, PanelTab, StudioLayout, TimelineRow};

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

/// 视口与无头渲染 / 场景 / 物理桥接状态。
pub struct ViewportBridge {
    pub camera: OrbitCamera,
    pub shading: ShadingMode,
    pub loaded_file: Option<PathBuf>,
    /// 最近一次 adapter 探测摘要（含“无 adapter”说明）。
    pub adapter_report: Option<String>,
    pub render_status: String,
    /// 已加载的场景文档（`studio-scene` 真实解析结果）；`None` 表示尚未加载。
    pub scene: Option<SceneDocument>,
    /// 最近一次场景加载错误（含错误码与原因）。
    pub load_error: Option<String>,
    /// 最近一次加载进度阶段摘要。
    pub load_progress: Option<String>,
    /// 物理实例配置（`studio-physics` 真实结构体，默认值即本窗口使用的配置）。
    pub physics: PhysicsConfig,
    /// 物理三缓冲环（真实环形缓冲；独立观察窗口内暂无求解器发布帧）。
    pub ring: TripleRing,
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
            scene: None,
            load_error: None,
            load_progress: None,
            physics: PhysicsConfig::default(),
            ring: TripleRing::new(),
            texture: None,
        }
    }
}

impl ViewportBridge {
    pub fn new() -> Self {
        Self::default()
    }

    /// 读取拖放文件入口，仅接受 `.humanoit` / `.glb` / `.gltf` / `.usd*`；
    /// 命中后走 `studio-scene` 真实 loader 解析。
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
            if matches!(
                ext.as_str(),
                "humanoit" | "glb" | "gltf" | "usda" | "usd" | "usdc" | "usdz"
            ) {
                self.load_scene(&path, layout);
            } else {
                layout.push_record(
                    CommandKind::Load,
                    format!("忽略不支持的文件类型：{}", path.display()),
                );
            }
        }
    }

    /// 用 `studio-scene` 真实加载器解析场景文件；结果与错误均进入真实状态。
    pub fn load_scene(&mut self, path: &Path, layout: &mut StudioLayout) {
        self.load_error = None;
        self.load_progress = Some("读取中…".to_string());
        let opts = CacheOptions::default();
        let mut last_progress: Option<LoadProgress> = None;
        let result = studio_scene::load_auto(path, &opts, &mut |p| last_progress = Some(p));
        match result {
            Ok(doc) => {
                let meshes = doc.mesh_count();
                let verts = doc.vertex_count();
                let tris = doc.triangle_count();
                let mats = doc.materials.len();
                let bones = doc.skeleton.as_ref().map(|s| s.bones.len()).unwrap_or(0);
                // 取景：轨道相机目标对准场景包围盒中心，距离按半径自适应。
                if let Some((center, radius)) = scene_bridge::scene_bounds(&doc) {
                    self.camera.target = center;
                    self.camera.distance = (radius * 1.6 + 0.3).clamp(0.3, 50.0);
                }
                self.scene = Some(doc);
                self.loaded_file = Some(path.to_path_buf());
                self.load_progress =
                    last_progress.map(|p| format!("{} {}%", p.phase.as_str(), p.percent));
                layout.push_record(
                    CommandKind::Load,
                    format!(
                        "已加载 {}：网格 {meshes} / 顶点 {verts} / 三角形 {tris} / 材质 {mats} / 骨骼 {bones}",
                        path.display()
                    ),
                );
            }
            Err(e) => {
                self.load_error = Some(e.to_string());
                self.load_progress = None;
                layout.push_record(
                    CommandKind::Load,
                    format!("加载 {} 失败：{e}", path.display()),
                );
            }
        }
    }

    /// 把一条订阅快照记入时间轴观测历史（去重由 `StudioLayout` 负责）。
    pub fn observe_snapshot(&mut self, layout: &mut StudioLayout, snapshot: &SessionSnapshot) {
        let action = snapshot.action.as_ref();
        layout.push_history(TimelineRow {
            generation: snapshot.generation,
            action: action
                .map(|a| a.name.clone())
                .unwrap_or_else(|| "—".to_string()),
            frame: action.and_then(|a| a.frame),
            collected_at: snapshot.collected_at.clone(),
        });
    }

    /// 由已加载的真实场景文档组装渲染数据；无场景 / 空网格 / 非法索引时返回真实错误。
    fn build_preview_scene(&self) -> Result<SceneRenderData, String> {
        let doc = self
            .scene
            .as_ref()
            .ok_or_else(|| "尚未加载场景文件；拖入 .humanoit / .glb 后再渲染预览".to_string())?;
        let mut camera = Camera::default();
        camera.position = self.camera.eye_position();
        camera.target = self.camera.target;
        scene_bridge::build_scene_render_data(doc, camera, self.shading).map_err(|e| e.to_string())
    }

    /// 调用 `studio-render` 无头渲染一张预览；无场景 / 无 adapter 时如实记录，不伪造成功。
    pub fn render_preview(&mut self, ctx: &egui::Context, layout: &mut StudioLayout) {
        let scene = match self.build_preview_scene() {
            Ok(scene) => scene,
            Err(e) => {
                self.render_status = format!("未渲染：{e}");
                layout.push_record(CommandKind::Render, format!("预览未执行：{e}"));
                return;
            }
        };
        let mesh_count = scene.meshes.len();
        let vertex_count: usize = scene.meshes.iter().map(|m| m.vertex_count()).sum();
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
                    self.render_status = format!(
                        "预览已渲染 {w}×{h}（{}；网格 {mesh_count} / 顶点 {vertex_count}）",
                        self.shading.label()
                    );
                    layout.push_record(
                        CommandKind::Render,
                        format!(
                            "渲染预览：{}，网格 {mesh_count} / 顶点 {vertex_count}，adapter={}",
                            self.shading.label(),
                            renderer.adapter_info().name
                        ),
                    );
                }
                Err(e) => {
                    self.render_status = format!("渲染失败: {e}");
                    layout.push_record(CommandKind::Render, format!("渲染失败: {e}"));
                }
            },
            Err(RenderError::NoAdapter { .. }) => {
                self.adapter_report =
                    Some("无可用 GPU adapter（CPU-only 环境，软件回退亦不可用）".into());
                self.render_status = "未实际渲染：环境无 adapter".into();
                layout.push_record(
                    CommandKind::Render,
                    "无头渲染探测：无 adapter，跳过 GPU 渲染断言".to_string(),
                );
            }
            Err(e) => {
                self.render_status = format!("初始化失败: {e}");
                layout.push_record(CommandKind::Render, format!("渲染初始化失败: {e}"));
            }
        }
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
                    layout
                        .push_record(CommandKind::User, format!("切换 shading：{}", mode.label()));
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

    /// 场景大纲（Outliner）面板内容：真实场景文档层级 + 订阅工程摘要。
    pub fn outliner_panel(
        &self,
        ui: &mut egui::Ui,
        _layout: &StudioLayout,
        snapshot: Option<&SessionSnapshot>,
    ) {
        ui.heading("场景大纲");
        ui.separator();

        match &self.scene {
            Some(doc) => {
                ui.label(format!(
                    "📄 {}（{}）",
                    doc.source
                        .path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "<内存文档>".into()),
                    doc.source.format.as_str()
                ));
                ui.label(format!(
                    "大小 {} B；sha256 {}…",
                    doc.source.bytes,
                    &doc.source.sha256[..doc.source.sha256.len().min(12)]
                ));
                ui.label(format!(
                    "网格 {} · 顶点 {} · 三角形 {} · 材质 {} · 骨骼 {}",
                    doc.mesh_count(),
                    doc.vertex_count(),
                    doc.triangle_count(),
                    doc.materials.len(),
                    doc.skeleton.as_ref().map(|s| s.bones.len()).unwrap_or(0)
                ));
                ui.separator();
                ui.strong("部件 / 网格");
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for mesh in &doc.meshes {
                            ui.label(format!(
                                "▸ {}（{} 顶点 / {} 三角形）{}",
                                mesh.name,
                                mesh.vertex_count(),
                                mesh.triangle_count(),
                                mesh.material
                                    .as_ref()
                                    .map(|m| format!(" · 材质 {m}"))
                                    .unwrap_or_default()
                            ));
                        }
                        if doc.meshes.is_empty() {
                            ui.label(egui::RichText::new("（场景无网格）").weak());
                        }
                    });
                if let Some(skel) = &doc.skeleton {
                    ui.separator();
                    ui.label(format!(
                        "骨骼骨架：{}（{} 根）",
                        skel.name,
                        skel.bones.len()
                    ));
                }
                if !doc.animations.is_empty() {
                    ui.separator();
                    ui.label(format!("动画 {} 条", doc.animations.len()));
                    for anim in &doc.animations {
                        ui.label(format!("  · {}（通道 {}）", anim.name, anim.channel_count));
                    }
                }
                if !doc.attachments.is_empty() {
                    ui.separator();
                    ui.label(format!("附件 {} 个", doc.attachments.len()));
                }
            }
            None => {
                ui.label(egui::RichText::new("尚未加载场景文件").weak());
                ui.label("拖入 .humanoit / .glb 后在此显示网格、材质与骨骼层级。");
                if let Some(err) = &self.load_error {
                    ui.colored_label(egui::Color32::LIGHT_RED, format!("加载错误：{err}"));
                }
                if let Some(snap) = snapshot {
                    if let Some(project) = &snap.project {
                        ui.separator();
                        ui.label("订阅会话工程摘要");
                        ui.label(format!(
                            "{}（{} B，sha256 {}…，版本 {:?}）",
                            project.name,
                            project.bytes,
                            &project.sha256[..project.sha256.len().min(12)],
                            project.project_version
                        ));
                    }
                }
            }
        }
    }

    /// Inspector 面板内容（材质 / 物理 / AI 页签）。
    pub fn inspector_panel(
        &mut self,
        ui: &mut egui::Ui,
        layout: &mut StudioLayout,
        snapshot: Option<&SessionSnapshot>,
    ) {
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
            InspectorTab::Material => self.material_tab(ui, layout),
            InspectorTab::Physics => self.physics_tab(ui, layout, snapshot),
            InspectorTab::Ai => self.ai_tab(ui, layout),
        }
    }

    /// 材质页签：列出已加载场景的全部 PBR 材质与参数；未加载时如实说明。
    fn material_tab(&self, ui: &mut egui::Ui, layout: &StudioLayout) {
        ui.label(format!("当前 shading：{}", self.shading.label()));
        match &self.scene {
            Some(doc) => {
                if doc.materials.is_empty() {
                    ui.label(egui::RichText::new("场景未嵌入材质参数").weak());
                    return;
                }
                egui::ScrollArea::vertical()
                    .max_height(280.0)
                    .show(ui, |ui| {
                        for mat in &doc.materials {
                            ui.group(|ui| {
                                ui.strong(format!("{} · {}", mat.id, mat.name));
                                ui.label(format!("shader：{}", mat.shader));
                                let [r, g, b, a] = mat.base_color;
                                ui.label(format!("基础色：rgba({r:.2}, {g:.2}, {b:.2}, {a:.2})"));
                                ui.label(format!(
                                    "Metallic {:.2} · Roughness {:.2} · Opacity {:.2} · 双面 {}",
                                    mat.metallic,
                                    mat.roughness,
                                    mat.opacity,
                                    if mat.double_sided { "是" } else { "否" }
                                ));
                                let maps = &mat.maps;
                                ui.label(format!(
                                    "贴图：颜色 {} · 法线 {} · 粗糙度 {} · 遮挡 {} · 透明 {}",
                                    maps.color.as_deref().unwrap_or("—"),
                                    maps.normal.as_deref().unwrap_or("—"),
                                    maps.roughness.as_deref().unwrap_or("—"),
                                    maps.occlusion.as_deref().unwrap_or("—"),
                                    maps.opacity.as_deref().unwrap_or("—"),
                                ));
                            });
                        }
                    });
                let _ = layout;
            }
            None => {
                ui.label(
                    egui::RichText::new("尚未加载 SceneDocument，无可读的材质 PBR 参数。").weak(),
                );
            }
        }
    }

    /// 物理页签：真实 `PhysicsConfig`、三缓冲环状态、热力图开关与订阅布料统计。
    fn physics_tab(
        &mut self,
        ui: &mut egui::Ui,
        layout: &mut StudioLayout,
        snapshot: Option<&SessionSnapshot>,
    ) {
        let cfg = &self.physics;
        ui.strong("物理配置");
        ui.label(format!("帧率：{:.0} Hz", cfg.steps_per_second));
        ui.label(format!("子步数：{}", cfg.substeps));
        ui.label(format!(
            "约束覆盖次数：{}（0 = 轮廓默认）",
            cfg.override_passes
        ));
        let sleep = if cfg.sleep_quiet_steps <= 0 {
            "关闭".to_string()
        } else {
            format!("开启（安静 {} tick 后逐片 sleep）", cfg.sleep_quiet_steps)
        };
        ui.label(format!("CpuSleep：{sleep}"));
        ui.label(format!(
            "惯性：平移 {:.2} · 旋转 {:.2}",
            cfg.inertia_translation, cfg.inertia_rotation
        ));
        ui.label(format!(
            "根速度：({:.2}, {:.2}, {:.2}) m/s",
            cfg.root_velocity[0], cfg.root_velocity[1], cfg.root_velocity[2]
        ));

        ui.separator();
        ui.strong("三缓冲环");
        let seq = self.ring.latest_seq();
        match self.ring.latest() {
            Some(frame) => {
                let points: usize = frame.layers.iter().map(|l| l.xyz.len()).sum();
                ui.label(format!(
                    "最新帧序号 {}；层 {}；点 {}",
                    frame.seq,
                    frame.layers.len(),
                    points
                ));
            }
            None => {
                ui.label(
                    egui::RichText::new(format!(
                        "尚无已发布帧（环序号 {seq}）；独立观察窗口内未运行物理求解器"
                    ))
                    .weak(),
                );
            }
        }

        ui.separator();
        let before = layout.heatmap_enabled;
        ui.checkbox(&mut layout.heatmap_enabled, "显示接触热力图");
        if layout.heatmap_enabled != before {
            layout.push_record(
                CommandKind::Physics,
                format!(
                    "热力图{}",
                    if layout.heatmap_enabled {
                        "开启"
                    } else {
                        "关闭"
                    }
                ),
            );
        }

        if let Some(snap) = snapshot {
            if let Some(cloth) = &snap.cloth {
                ui.separator();
                ui.strong("订阅布料统计");
                ui.label(format!(
                    "ticks={} · contact_steps={} · 全部有限={}",
                    cloth.ticks,
                    cloth.contact_steps,
                    if cloth.all_finite { "是" } else { "否" }
                ));
            }
        }
    }

    /// AI 页签：命令 / 事件记录与分类计数。
    fn ai_tab(&self, ui: &mut egui::Ui, layout: &StudioLayout) {
        let totals: Vec<String> = CommandKindIter::ALL
            .iter()
            .map(|k| format!("{} {}", k.label(), layout.records_by_kind(*k)))
            .collect();
        ui.label(totals.join(" · "));
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(280.0)
            .show(ui, |ui| {
                if layout.records.is_empty() {
                    ui.label(egui::RichText::new("暂无命令记录").weak());
                }
                for entry in layout.records.iter().rev().take(60) {
                    ui.label(format!(
                        "#{} [{}] {} — {}",
                        entry.seq,
                        entry.kind.label(),
                        entry.at,
                        entry.message
                    ));
                }
            });
    }

    /// 时间轴 + AI 命令日志面板内容。
    pub fn timeline_panel(&self, ui: &mut egui::Ui, layout: &mut StudioLayout) {
        ui.horizontal(|ui| {
            ui.strong("时间轴");
            match layout.playhead_row() {
                Some(row) => {
                    ui.label(format!(
                        "代次 {} · 动作 {} · 帧 {}",
                        row.generation,
                        row.action,
                        row.frame
                            .map(|f| f.to_string())
                            .unwrap_or_else(|| "—".into())
                    ));
                }
                None => {
                    ui.label(egui::RichText::new("（尚无观测帧）").weak());
                }
            }
            if ui.button("清除历史").clicked() {
                layout.clear_history();
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(140.0)
            .show(ui, |ui| {
                if layout.history.is_empty() {
                    ui.label(egui::RichText::new("等待会话快照…").weak());
                }
                for idx in 0..layout.history.len() {
                    let row = &layout.history[idx];
                    let selected = layout.selected_row == Some(idx);
                    let frame = row
                        .frame
                        .map(|f| f.to_string())
                        .unwrap_or_else(|| "—".into());
                    let response = ui.selectable_label(
                        selected,
                        format!(
                            "#{} 代{} · {} · 帧 {frame} · {}",
                            idx, row.generation, row.action, row.collected_at
                        ),
                    );
                    if response.clicked() {
                        layout.select_row(idx);
                    }
                }
            });
        ui.separator();
        ui.strong("AI 命令日志");
        egui::ScrollArea::vertical()
            .max_height(120.0)
            .show(ui, |ui| {
                if layout.records.is_empty() {
                    ui.label(egui::RichText::new("暂无命令记录").weak());
                }
                for entry in layout.records.iter().rev().take(40) {
                    ui.label(format!(
                        "#{} [{}] {}",
                        entry.seq,
                        entry.kind.label(),
                        entry.message
                    ));
                }
            });
    }
}

/// 供 `ai_tab` 遍历的分类常量（避免在面板内散落匹配）。
struct CommandKindIter;

impl CommandKindIter {
    const ALL: [CommandKind; 8] = [
        CommandKind::Connect,
        CommandKind::State,
        CommandKind::Frame,
        CommandKind::Fault,
        CommandKind::Load,
        CommandKind::Render,
        CommandKind::Physics,
        CommandKind::User,
    ];
}

/// 订阅会话最新帧的只读视图（纹理句柄 + 元数据），供视口标签展示。
pub struct SessionFrameView {
    pub texture: egui::TextureHandle,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    pub decode_ms: f64,
    pub path: String,
    pub timestamp: Option<String>,
    pub offline_test: bool,
    pub original_size: bool,
}

/// `egui_dock` 标签渲染器：把四个工作室面板挂到停靠布局上。
pub struct StudioTabViewer<'a> {
    pub viewport: &'a mut ViewportBridge,
    pub layout: &'a mut StudioLayout,
    pub snapshot: Option<&'a SessionSnapshot>,
    pub session_frame: Option<&'a SessionFrameView>,
}

impl<'a> TabViewer for StudioTabViewer<'a> {
    type Tab = PanelTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        egui::Id::unique(*tab)
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        tab.title().into()
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Self::Tab) {
        match *tab {
            PanelTab::Outliner => self.viewport.outliner_panel(ui, self.layout, self.snapshot),
            PanelTab::Viewport => {
                let ctx = ui.ctx().clone();
                self.viewport.toolbar(ui, &ctx, self.layout);
                self.viewport.preview_area(ui, &ctx, self.layout);
                ui.separator();
                Self::render_session_frame(ui, self.session_frame);
            }
            PanelTab::Inspector => self
                .viewport
                .inspector_panel(ui, self.layout, self.snapshot),
            PanelTab::Timeline => self.viewport.timeline_panel(ui, self.layout),
        }
    }

    fn is_closeable(&self, _tab: &Self::Tab) -> bool {
        false
    }
}

impl<'a> StudioTabViewer<'a> {
    /// 订阅会话最新帧（只读引用）；无帧时显示等待提示。
    fn render_session_frame(ui: &mut egui::Ui, frame: Option<&SessionFrameView>) {
        match frame {
            Some(frame) => {
                let image = egui::Image::from_texture(egui::load::SizedTexture::from_handle(
                    &frame.texture,
                ));
                let image = if frame.original_size {
                    image.fit_to_original_size(1.0)
                } else {
                    image.fit_to_fraction(egui::Vec2::splat(1.0))
                };
                ui.add(image);
                ui.label(format!(
                    "{}：{}×{}，PNG {} B，解码 {:.1} ms，路径：{}，时间：{}",
                    if frame.offline_test {
                        "离线测试帧（非会话证据）"
                    } else {
                        "最新帧（只读订阅引用）"
                    },
                    frame.width,
                    frame.height,
                    frame.bytes,
                    frame.decode_ms,
                    frame.path,
                    frame.timestamp.clone().unwrap_or_else(|| "—".into())
                ));
                if !frame.offline_test {
                    ui.label("观察窗口只读取 studiod 提供的最新帧文件，不打开第二个游戏页面，不额外启动渲染或布料进程。");
                }
            }
            None => {
                ui.centered_and_justified(|ui| {
                    ui.label("等待最新有效帧…（后台会话与物理继续运行，窗口关闭不影响任务）");
                });
            }
        }
    }
}

/// 初始停靠布局：大纲左 / 视口中 / Inspector 右 / 时间轴底部。
pub fn default_dock_state() -> DockState<PanelTab> {
    let mut dock = DockState::new(vec![PanelTab::Viewport]);
    let surface = dock.main_surface_mut();
    surface.split_left(NodeIndex::root(), 0.22, vec![PanelTab::Outliner]);
    surface.split_right(NodeIndex::root(), 0.24, vec![PanelTab::Inspector]);
    surface.split_below(NodeIndex::root(), 0.28, vec![PanelTab::Timeline]);
    dock
}

/// 在给定 `Ui` 内渲染整个可停靠工作区。
pub fn show_dock(
    ui: &mut egui::Ui,
    dock: &mut DockState<PanelTab>,
    viewport: &mut ViewportBridge,
    layout: &mut StudioLayout,
    snapshot: Option<&SessionSnapshot>,
    session_frame: Option<&SessionFrameView>,
) {
    let mut viewer = StudioTabViewer {
        viewport,
        layout,
        snapshot,
        session_frame,
    };
    DockArea::new(dock)
        .style(Style::from_egui(ui.style().as_ref()))
        .show_inside(ui, &mut viewer);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_orbit_and_zoom_stay_bounded() {
        let mut cam = OrbitCamera::default();
        cam.orbit(40.0, 60.0);
        assert!(cam.elevation.abs() <= 1.4);
        let before = cam.distance;
        cam.zoom(200.0);
        assert!(cam.distance > before);
        cam.zoom(-1000.0);
        assert!((0.3..=50.0).contains(&cam.distance));
        cam.frame_selected();
        assert_eq!(cam.target, [0.0, 0.0, 0.0]);
        assert_eq!(cam.distance, 3.0);
    }

    #[test]
    fn default_bridge_holds_real_config_and_empty_ring() {
        let bridge = ViewportBridge::default();
        assert!(bridge.scene.is_none());
        assert!(bridge.load_error.is_none());
        assert_eq!(bridge.ring.latest_seq(), 0);
        assert!(bridge.ring.latest().is_none());
        assert_eq!(bridge.physics.steps_per_second, 60.0);
    }

    #[test]
    fn observe_snapshot_records_timeline_row_and_dedups() {
        let mut bridge = ViewportBridge::default();
        let mut layout = StudioLayout::default();
        let snap: SessionSnapshot = serde_json::from_value(serde_json::json!({
            "session_id": "s1",
            "generation": 3,
            "worker": {"pid": 1, "browser_id": "b", "page_id": "p", "webgl_context_id": "g",
                "cloth_process_ids": [], "load_count": 1, "active_cloth_connections": 1},
            "phase": "running",
            "collected_at": "2026-12-21T00:00:00Z",
            "latest_valid_frame_at": "2026-12-21T00:00:00Z",
            "ready_at": "2026-12-21T00:00:00Z",
            "action": {"name": "walk", "frame": 7, "since": "2026-12-21T00:00:00Z"},
            "position": {"x": 0.0, "y": 0.0, "z": 0.0, "height": 0.0},
            "cloth": {"ticks": 1, "contact_steps": 1, "all_finite": true},
            "stale": false
        }))
        .unwrap();
        bridge.observe_snapshot(&mut layout, &snap);
        let row = layout.latest_row().expect("应记录一行时间轴");
        assert_eq!(row.generation, 3);
        assert_eq!(row.action, "walk");
        assert_eq!(row.frame, Some(7));
        bridge.observe_snapshot(&mut layout, &snap);
        assert_eq!(layout.history.len(), 1, "重复快照应去重");
    }
}
