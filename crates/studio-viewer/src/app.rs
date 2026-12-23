//! egui / eframe 原生观察窗口（M1-08）。
//!
//! 选定基线依据：`docs/reports/m1-viewer-choice.md`（M1-11）——Jian 在本环境
//! 无法挂载呈现表面、保真未核对、无实测收益，故按 egui / eframe 基线推进。

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui;
use studio_host::assets::{status_view, AssetConfig, ConsentStore, FirstRunStatus};
use studio_protocol::{FrameEvent, LoadPhase, SessionSnapshot, SubscribeFaultEvent};

use crate::client::{connect_viewer, resolve_endpoint, ViewerClient};
use crate::dock::{CommandKind, StudioLayout};
use crate::viewport::{default_dock_state, show_dock, SessionFrameView, ViewportBridge};
use egui_dock::DockState;

#[derive(Debug, Clone)]
pub struct ViewerConfig {
    pub endpoint: Option<String>,
    pub discovery: Option<PathBuf>,
    pub session_id: String,
    pub skip_first_run: bool,
    pub duration_secs: Option<f64>,
    pub metrics_path: Option<PathBuf>,
    pub slow_ms: u64,
    pub offline_frame: Option<PathBuf>,
    pub state_dir: Option<PathBuf>,
    pub auto_reconnect: bool,
}

impl Default for ViewerConfig {
    fn default() -> Self {
        Self {
            endpoint: None,
            discovery: None,
            session_id: "s1".into(),
            skip_first_run: false,
            duration_secs: None,
            metrics_path: None,
            slow_ms: 0,
            offline_frame: None,
            state_dir: None,
            auto_reconnect: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewPref {
    Front,
    Back,
    Side,
    Free,
}

impl ViewPref {
    fn label(self) -> &'static str {
        match self {
            ViewPref::Front => "正面",
            ViewPref::Back => "背面",
            ViewPref::Side => "侧面",
            ViewPref::Free => "自由",
        }
    }
}

#[derive(Clone)]
struct FrameDisplay {
    path: String,
    timestamp: Option<String>,
    width: u32,
    height: u32,
    bytes: u64,
    decode_ms: f64,
    texture: egui::TextureHandle,
    offline_test: bool,
}

#[derive(Debug, Clone)]
struct LoadedPng {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    bytes: u64,
    decode_ms: f64,
}

fn decode_png(path: &Path) -> Result<LoadedPng, String> {
    let t0 = Instant::now();
    let bytes =
        std::fs::read(path).map_err(|e| format!("读取 PNG `{}` 失败: {e}", path.display()))?;
    let img = image::load_from_memory(&bytes).map_err(|e| format!("PNG 解码失败: {e}"))?;
    let rgba_img = img.to_rgba8();
    let (width, height) = rgba_img.dimensions();
    let rgba = rgba_img.into_raw();
    Ok(LoadedPng {
        width,
        height,
        rgba,
        bytes: bytes.len() as u64,
        decode_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

fn install_cjk_font(ctx: &egui::Context) -> String {
    // 候选路径按平台由 studio-platform 统一发现（Linux Noto/Droid/WQY、
    // macOS PingFang/Hiragino、Windows 微软雅黑/黑体/宋体）。
    let Some(path) = studio_platform::find_cjk_font() else {
        return "missing".to_string();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return "missing".to_string();
    };
    let mut fonts = egui::FontDefinitions::default();
    let data = egui::FontData::from_owned(bytes);
    fonts.font_data.insert("cjk".to_string(), data.into());
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "cjk".to_string());
    ctx.set_fonts(fonts);
    path.display().to_string()
}

/// 首次启动页状态（只读 M1-03 的确认与资源检查视图）。
struct FirstRunState {
    config: AssetConfig,
    state_file: Option<String>,
    result: Result<FirstRunStatus, String>,
}

impl FirstRunState {
    fn load(state_dir: Option<PathBuf>) -> Self {
        let mut config = AssetConfig {
            redact_paths: true,
            ..AssetConfig::default()
        };
        if let Some(dir) = state_dir {
            config.state_dir = Some(dir);
        }
        let state_file = config.state_file().map(|p| p.display().to_string());
        let result = Self::compute(&config);
        Self {
            config,
            state_file,
            result,
        }
    }

    fn compute(config: &AssetConfig) -> Result<FirstRunStatus, String> {
        let store = ConsentStore::load(config).map_err(|e| format!("读取本机确认记录失败: {e}"))?;
        status_view(config, &store).map_err(|e| format!("资源状态检查失败: {e}"))
    }

    fn retry(&mut self) {
        self.result = Self::compute(&self.config);
    }
}

pub struct ViewerApp {
    config: ViewerConfig,
    started: Instant,
    started_unix: f64,
    font_cjk: String,
    first_run: Option<FirstRunState>,
    screen: Screen,
    endpoint: Option<String>,
    endpoint_error: Option<String>,
    serial_counter: Arc<AtomicU64>,
    client: Option<ViewerClient>,
    connect_error: Option<String>,
    last_connect_attempt: Option<Instant>,
    reconnects: u64,
    connect_ms: Option<f64>,
    connect_samples_ms: Vec<f64>,
    disconnect_count: u64,
    last_disconnect_at: Option<Instant>,
    reconnect_delay_ms: Vec<f64>,
    frames_since_connect: u64,
    frames_after_reconnect: u64,
    last_state: Option<SessionSnapshot>,
    frame: Option<FrameDisplay>,
    last_fault: Option<SubscribeFaultEvent>,
    paused: bool,
    view_pref: ViewPref,
    original_size: bool,
    show_metrics_panel: bool,
    first_state: Option<Instant>,
    first_frame: Option<Instant>,
    first_input: Option<Instant>,
    frames_shown: u64,
    frames_failed: u64,
    frame_decode_samples: Vec<f64>,
    frame_time_samples: Vec<f64>,
    last_ui_tick: Option<Instant>,
    shown_skipped_last: u64,
    /// Phase 2 工作室布局状态（Outliner / Inspector / Timeline / 可分离窗口）。
    layout: StudioLayout,
    /// `egui_dock` 停靠状态（面板拖拽、停靠、弹出独立窗口均由此驱动）。
    dock: DockState<crate::dock::PanelTab>,
    /// Phase 2 视口与 `studio-render` 无头渲染桥接。
    viewport: ViewportBridge,
    /// 最近一次已记录的会话代次（用于状态变化记录，避免重复刷屏）。
    last_generation: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    FirstRun,
    Observe,
}

impl ViewerApp {
    pub fn new(cc: &eframe::CreationContext<'_>, config: ViewerConfig) -> Self {
        let started = Instant::now();
        let started_unix = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs_f64())
            .unwrap_or(0.0);
        let font_cjk = install_cjk_font(&cc.egui_ctx);
        let first_run = Some(FirstRunState::load(config.state_dir.clone()));
        let screen = if config.skip_first_run {
            Screen::Observe
        } else {
            Screen::FirstRun
        };
        let mut app = Self {
            config,
            started,
            started_unix,
            font_cjk,
            first_run,
            screen,
            endpoint: None,
            endpoint_error: None,
            serial_counter: Arc::new(AtomicU64::new(0)),
            client: None,
            connect_error: None,
            last_connect_attempt: None,
            reconnects: 0,
            connect_ms: None,
            connect_samples_ms: Vec::new(),
            disconnect_count: 0,
            last_disconnect_at: None,
            reconnect_delay_ms: Vec::new(),
            frames_since_connect: 0,
            frames_after_reconnect: 0,
            last_state: None,
            frame: None,
            last_fault: None,
            paused: false,
            view_pref: ViewPref::Front,
            original_size: true,
            show_metrics_panel: false,
            first_state: None,
            first_frame: None,
            first_input: None,
            frames_shown: 0,
            frames_failed: 0,
            frame_decode_samples: Vec::new(),
            frame_time_samples: Vec::new(),
            last_ui_tick: None,
            shown_skipped_last: 0,
            layout: StudioLayout::default(),
            dock: default_dock_state(),
            viewport: ViewportBridge::default(),
            last_generation: None,
        };
        if let Some(path) = app.config.offline_frame.clone() {
            match decode_png(&path) {
                Ok(png) => {
                    let tex = cc.egui_ctx.load_texture(
                        "offline-test-frame",
                        egui::ColorImage::from_rgba_unmultiplied(
                            [png.width as usize, png.height as usize],
                            &png.rgba,
                        ),
                        egui::TextureOptions::NEAREST,
                    );
                    app.frame = Some(FrameDisplay {
                        path: path.display().to_string(),
                        timestamp: None,
                        width: png.width,
                        height: png.height,
                        bytes: png.bytes,
                        decode_ms: png.decode_ms,
                        texture: tex,
                        offline_test: true,
                    });
                }
                Err(e) => app.connect_error = Some(e),
            }
        }
        if screen == Screen::Observe {
            app.attempt_connect();
        }
        app
    }

    fn input_mark(&mut self) {
        self.first_input.get_or_insert_with(Instant::now);
    }

    fn resolve_endpoint_once(&mut self) -> Result<String, String> {
        if let Some(ep) = &self.endpoint {
            return Ok(ep.clone());
        }
        match resolve_endpoint(
            self.config.endpoint.as_deref(),
            self.config.discovery.as_deref(),
        ) {
            Ok(ep) => {
                self.endpoint = Some(ep.clone());
                self.endpoint_error = None;
                Ok(ep)
            }
            Err(e) => {
                self.endpoint_error = Some(e.to_string());
                Err(e.to_string())
            }
        }
    }

    fn attempt_connect(&mut self) {
        self.last_connect_attempt = Some(Instant::now());
        let endpoint = match self.resolve_endpoint_once() {
            Ok(ep) => ep,
            Err(_) => return,
        };
        let t0 = Instant::now();
        match connect_viewer(
            &endpoint,
            &self.config.session_id,
            self.serial_counter.clone(),
        ) {
            Ok(client) => {
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                self.connect_ms = Some(ms);
                self.connect_samples_ms.push(ms);
                if let Some(last) = self.last_disconnect_at {
                    self.reconnect_delay_ms
                        .push(last.elapsed().as_secs_f64() * 1000.0);
                }
                self.reconnects += 1;
                self.frames_since_connect = 0;
                self.connect_error = None;
                self.last_fault = None;
                self.layout.push_record(
                    CommandKind::Connect,
                    format!("订阅已建立（序号 {}）", self.reconnects),
                );
                // 最新快照由 include_latest 播种到邮箱，下一帧 poll 时取走。
                self.client = Some(client);
            }
            Err(e) => {
                self.connect_error = Some(e.to_string());
                self.layout
                    .push_record(CommandKind::Connect, format!("连接失败：{e}"));
            }
        }
    }

    fn poll_client(&mut self, ctx: &egui::Context) {
        if self.client.is_none() {
            if self.screen == Screen::Observe
                && self.config.auto_reconnect
                && self
                    .last_connect_attempt
                    .map(|t| t.elapsed() >= Duration::from_secs(2))
                    .unwrap_or(false)
            {
                self.attempt_connect();
            }
            return;
        }
        let closed = self
            .client
            .as_ref()
            .map(|c| c.mailbox().is_closed())
            .unwrap_or(false);
        if !closed && !self.paused {
            let updates = self
                .client
                .as_ref()
                .map(|c| c.mailbox().take_latest())
                .unwrap_or_default();
            if let Some(state) = updates.state {
                self.first_state.get_or_insert_with(Instant::now);
                self.viewport.observe_snapshot(&mut self.layout, &state);
                let changed = self.last_generation != Some(state.generation);
                if changed {
                    self.layout.push_record(
                        CommandKind::State,
                        format!(
                            "快照代次 {}（{}）",
                            state.generation,
                            state
                                .action
                                .as_ref()
                                .map(|a| a.name.as_str())
                                .unwrap_or("—")
                        ),
                    );
                    self.last_generation = Some(state.generation);
                }
                self.last_state = Some(state);
            }
            if let Some(frame_ev) = updates.frame {
                let path = frame_ev.latest_png_path.clone();
                self.apply_frame_event(frame_ev, ctx);
                if let Some(path) = path {
                    self.layout
                        .push_record(CommandKind::Frame, format!("最新画面：{path}"));
                }
            }
            if let Some(fault) = updates.fault {
                self.layout
                    .push_record(CommandKind::Fault, format!("故障：{}", fault.error.message));
                self.last_fault = Some(fault);
            }
        } else if closed {
            if let Some(mut c) = self.client.take() {
                c.disconnect();
            }
            self.disconnect_count += 1;
            self.last_disconnect_at = Some(Instant::now());
            self.last_connect_attempt = Some(Instant::now());
        }
    }

    fn apply_frame_event(&mut self, ev: FrameEvent, ctx: &egui::Context) {
        let Some(path_str) = ev.latest_png_path.clone() else {
            return;
        };
        // 未经解码的路径只保留引用；失败不崩溃，计数并展示错误。
        let path = PathBuf::from(&path_str);
        match decode_png(&path) {
            Ok(png) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [png.width as usize, png.height as usize],
                    &png.rgba,
                );
                let texture = ctx.load_texture(
                    format!("viewer-frame-{}", self.frames_shown),
                    image,
                    egui::TextureOptions::NEAREST,
                );
                self.frame = Some(FrameDisplay {
                    path: path_str,
                    timestamp: ev.latest_frame_at.clone(),
                    width: png.width,
                    height: png.height,
                    bytes: png.bytes,
                    decode_ms: png.decode_ms,
                    texture,
                    offline_test: false,
                });
                self.frames_shown += 1;
                self.frames_since_connect += 1;
                if self.reconnects > 1 {
                    self.frames_after_reconnect += 1;
                }
                self.frame_decode_samples.push(png.decode_ms);
                self.first_frame.get_or_insert_with(Instant::now);
            }
            Err(e) => {
                self.frames_failed += 1;
                self.connect_error = Some(format!("最新帧无法显示: {e}"));
            }
        }
    }

    fn poll_data(&mut self) {
        if self.screen != Screen::Observe {
            return;
        }
        let closed = self
            .client
            .as_ref()
            .map(|c| c.mailbox().is_closed())
            .unwrap_or(false);
        if closed {
            if let Some(mut c) = self.client.take() {
                c.disconnect();
                self.disconnect_count += 1;
                self.last_disconnect_at = Some(Instant::now());
            }
            self.last_connect_attempt = Some(Instant::now());
        }
        // 实际轮询在 poll_client 中需要 ctx；这里仅做断开检测。
    }

    fn maybe_close(&mut self, ctx: &egui::Context) {
        if let Some(secs) = self.config.duration_secs {
            if self.started.elapsed().as_secs_f64() >= secs {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn render_first_run(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("first-run-header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("AI-3D-Studio 首次启动 · 资源与条款确认状态");
                ui.separator();
                ui.label("M1-03 用户选择复用 · 只读展示");
            });
        });
        let mut enter = false;
        let mut retry = false;
        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(
                    "条款的独立确认由 M1-03 的终端交互入口完成（studio-asset-consent），\
                     观察窗口只读取本机确认记录与资源状态，不代替用户接受条款。",
                );
                if let Some(fr) = &self.first_run {
                    if let Some(path) = &fr.state_file {
                        ui.label(format!("本机确认记录：{path}"));
                    }
                    ui.label(format!("资源根配置：offline={}（路径已脱敏）", fr.config.offline));
                    match &fr.result {
                        Err(e) => {
                            ui.colored_label(egui::Color32::LIGHT_RED, format!("检查失败：{e}"));
                            ui.label("可修正资源/确认记录后点击“重试检查”；或跳过本页直接连接既有会话。");
                        }
                        Ok(status) => {
                            ui.label(format!(
                                "状态生成时间：{}；共 {} 项资源",
                                status.generated_at,
                                status.resources.len()
                            ));
                            for r in &status.resources {
                                ui.separator();
                                ui.horizontal(|ui| {
                                    ui.strong(format!("{} · {}", r.id, r.title));
                                    if r.required {
                                        ui.label("[必需]");
                                    } else {
                                        ui.label("[可选]");
                                    }
                                    let (text, color) = if r.confirmed {
                                        ("已独立确认", egui::Color32::LIGHT_GREEN)
                                    } else {
                                        ("未确认 / 需终端交互确认", egui::Color32::YELLOW)
                                    };
                                    ui.colored_label(color, text);
                                });
                                ui.label(format!("来源：{}；发布者：{}；版本：{}", r.source, r.publisher, r.version));
                                ui.label(format!("用途：{}", r.purpose));
                                ui.label(format!(
                                    "条款：notices/{}；摘要：{}；摘要匹配：{}",
                                    r.terms.notice,
                                    r.terms.digest,
                                    r.terms
                                        .digest_match
                                        .map(|b| if b { "是" } else { "否" })
                                        .unwrap_or("—")
                                ));
                                ui.label(format!("本机记录状态：{}", r.local_state));
                                for a in &r.assets {
                                    ui.label(format!(
                                        "  · [{}] {}（必需={}，期望 {} B）",
                                        a.state, a.path, a.required, a.expected_bytes
                                    ));
                                }
                                ui.label("独立确认入口：cargo run -p studio-host --bin studio-asset-consent -- --state-dir <状态目录>");
                            }
                        }
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("重试检查").clicked() {
                        self.input_mark();
                        retry = true;
                    }
                    if ui.button("跳过并进入观察窗口").clicked() {
                        self.input_mark();
                        enter = true;
                    }
                    if ui.button("退出").clicked() {
                        self.input_mark();
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });
        if retry {
            if let Some(fr) = self.first_run.as_mut() {
                fr.retry();
            }
        }
        if enter {
            self.screen = Screen::Observe;
            if self.client.is_none() {
                self.attempt_connect();
            }
        }
    }

    fn render_observe(&mut self, ui: &mut egui::Ui) {
        let mut toggle_pause = false;
        let mut reconnect = false;
        let mut close = false;
        let mut view_click: Option<ViewPref> = None;
        let mut size_click = false;

        let stats = self.client.as_ref().map(|c| c.mailbox().stats());
        let connected = self.client.is_some();
        let endpoint_show = self.endpoint.clone().unwrap_or_else(|| "<未解析>".into());

        egui::Panel::top("viewer-status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("AI-3D-Studio 观察窗口（egui / eframe 基线）");
                ui.separator();
                ui.label(format!("会话：{}", self.config.session_id));
                ui.label(format!("端点：{}", endpoint_show));
                let (text, color) = if connected && self.config.auto_reconnect {
                    ("已连接（只读订阅）", egui::Color32::LIGHT_GREEN)
                } else {
                    ("已断开", egui::Color32::YELLOW)
                };
                ui.colored_label(color, text);
                ui.label(format!("连接序号：{}", self.reconnects));
                if self.paused {
                    ui.colored_label(egui::Color32::YELLOW, "已暂停显示（后台仍在推进）");
                }
                ui.checkbox(&mut self.show_metrics_panel, "指标面板");
                if self.show_metrics_panel {
                    if let Some(st) = &stats {
                        self.shown_skipped_last = st.skipped;
                    }
                    ui.label(format!(
                        "指标：shown_skipped_last={} skipped={} out_of_order={} frame_events={}",
                        self.shown_skipped_last,
                        stats.as_ref().map(|s| s.skipped).unwrap_or(0),
                        stats.as_ref().map(|s| s.out_of_order).unwrap_or(0),
                        stats.as_ref().map(|s| s.frame_events).unwrap_or(0),
                    ));
                }
            });
            ui.horizontal(|ui| {
                ui.label(format!("显示视角（偏好）：{}", self.view_pref.label()));
                for pref in [
                    ViewPref::Front,
                    ViewPref::Back,
                    ViewPref::Side,
                    ViewPref::Free,
                ] {
                    if ui
                        .selectable_label(self.view_pref == pref, pref.label())
                        .clicked()
                    {
                        self.input_mark();
                        view_click = Some(pref);
                    }
                }
                ui.separator();
                if ui
                    .button(if self.paused {
                        "继续（显示最新）"
                    } else {
                        "暂停显示"
                    })
                    .clicked()
                {
                    self.input_mark();
                    toggle_pause = true;
                }
                if ui.button("重连").clicked() {
                    self.input_mark();
                    reconnect = true;
                }
                if ui
                    .button(if self.original_size {
                        "适应窗口"
                    } else {
                        "1:1 原尺寸"
                    })
                    .clicked()
                {
                    self.input_mark();
                    size_click = true;
                }
                if ui.button("关闭窗口（后台继续）").clicked() {
                    self.input_mark();
                    close = true;
                }
            });
        });

        egui::Panel::top("viewer-state").show(ui, |ui| {
            if let Some(s) = &self.last_state {
                ui.horizontal(|ui| {
                    let phase = match s.phase {
                        LoadPhase::Queued => "queued",
                        LoadPhase::CheckingAssets => "checking_assets",
                        LoadPhase::OpeningPage => "opening_page",
                        LoadPhase::CreatingMaterials => "creating_materials",
                        LoadPhase::FirstFrame => "first_frame",
                        LoadPhase::PhysicsReady => "physics_ready",
                        LoadPhase::Running => "running",
                        LoadPhase::Fault => "fault",
                        LoadPhase::Stopped => "stopped",
                    };
                    ui.strong(format!("加载阶段：{phase}"));
                    ui.separator();
                    ui.label(format!("代次：{}", s.generation));
                    ui.label(format!(
                        "过时：{}{}",
                        if s.stale { "是" } else { "否" },
                        s.stale_reason
                            .as_ref()
                            .map(|r| format!("（{r}）"))
                            .unwrap_or_default()
                    ));
                    ui.label(format!("采集：{}", s.collected_at));
                });
                ui.horizontal(|ui| {
                    if let Some(a) = &s.action {
                        ui.label(format!(
                            "动作：{}{}",
                            a.name,
                            a.frame.map(|f| format!(" 帧 {f}")).unwrap_or_default()
                        ));
                    } else {
                        ui.label("动作：—");
                    }
                    ui.separator();
                    if let Some(p) = &s.position {
                        ui.label(format!(
                            "位置：x={:.3} y={:.3} z={:.3} 高度={:.3}m",
                            p.x, p.y, p.z, p.height
                        ));
                    } else {
                        ui.label("位置：—");
                    }
                    ui.separator();
                    if let Some(c) = &s.cloth {
                        ui.label(format!(
                            "布料：ticks={} contact_steps={} 全部有限={}",
                            c.ticks,
                            c.contact_steps,
                            if c.all_finite { "是" } else { "否" }
                        ));
                    } else {
                        ui.label("布料：—");
                    }
                });
                ui.horizontal(|ui| {
                    let w = &s.worker;
                    ui.label(format!(
                        "worker pid={:?} browser={:?} page={:?} webgl={:?}",
                        w.pid, w.browser_id, w.page_id, w.webgl_context_id
                    ));
                    ui.separator();
                    ui.label(format!(
                        "load_count={} cloth_connections={} cloth_pids={:?}",
                        w.load_count, w.active_cloth_connections, w.cloth_process_ids
                    ));
                });
                if let Some(p) = &s.project {
                    ui.label(format!(
                        "工程：{}（{} B，sha256 {}…，版本 {:?}）",
                        p.name,
                        p.bytes,
                        &p.sha256[..p.sha256.len().min(12)],
                        p.project_version
                    ));
                }
                if let Some(t) = &s.latest_valid_frame_at {
                    ui.label(format!("最近有效画面时间：{t}"));
                }
            } else {
                ui.label(
                    "尚未收到会话状态快照（连接后由 subscribe include_latest / state 事件更新）。",
                );
            }
            if let Some(f) = &self.last_fault {
                ui.colored_label(
                    egui::Color32::LIGHT_RED,
                    format!(
                        "故障事件：{} {}（session {} gen {}）",
                        f.session_id, f.error.message, f.session_id, f.generation
                    ),
                );
            }
            if let Some(err) = &self.connect_error {
                ui.colored_label(egui::Color32::YELLOW, format!("连接/帧提示：{err}"));
            }
            if let Some(err) = &self.endpoint_error {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("端点错误：{err}"));
            }
            if let Some(st) = &stats {
                ui.label(format!(
                    "订阅事件：receipt={} skipped={} state={} frame={} fault={} closed={:?}",
                    st.received,
                    st.skipped,
                    st.state_events,
                    st.frame_events,
                    st.fault_events,
                    st.closed
                ));
            }
        });

        // Phase 2 工作室布局：由 egui_dock 组织 Outliner / Viewport / Inspector /
        // Timeline 四个可停靠、可拖拽、可弹出独立窗口的面板。
        let session_frame = self.frame.as_ref().map(|f| SessionFrameView {
            texture: f.texture.clone(),
            width: f.width,
            height: f.height,
            bytes: f.bytes,
            decode_ms: f.decode_ms,
            path: f.path.clone(),
            timestamp: f.timestamp.clone(),
            offline_test: f.offline_test,
            original_size: self.original_size,
        });
        egui::CentralPanel::default().show(ui, |ui| {
            show_dock(
                ui,
                &mut self.dock,
                &mut self.viewport,
                &mut self.layout,
                self.last_state.as_ref(),
                session_frame.as_ref(),
            );
        });

        if toggle_pause {
            // 暂停期间不消费邮箱：新事件覆盖旧展示帧并计入 skipped；继续后下一帧
            // poll_client 取走最新状态与最新帧（最新值语义）。
            self.paused = !self.paused;
        }
        if let Some(pref) = view_click {
            self.view_pref = pref;
        }
        if size_click {
            self.original_size = !self.original_size;
        }
        if reconnect {
            if let Some(mut c) = self.client.take() {
                c.disconnect();
            }
            self.connect_error = None;
            self.last_fault = None;
            self.attempt_connect();
        }
        if close {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn write_metrics(&self) {
        let Some(path) = &self.config.metrics_path else {
            return;
        };
        let stats = self.client.as_ref().map(|c| c.mailbox().stats());
        let (median, p95) = median_p95(&self.frame_time_samples);
        let decode_avg = if self.frame_decode_samples.is_empty() {
            None
        } else {
            Some(
                self.frame_decode_samples.iter().sum::<f64>()
                    / self.frame_decode_samples.len() as f64,
            )
        };
        let state = self.last_state.as_ref().map(|s| {
            serde_json::json!({
                "session_id": s.session_id,
                "generation": s.generation,
                "phase": format!("{:?}", s.phase),
                "collected_at": s.collected_at,
                "stale": s.stale,
                "load_count": s.worker.load_count,
                "action": s.action.as_ref().map(|a| a.name.clone()),
                "cloth": s.cloth,
                "position": s.position,
            })
        });
        let metrics = serde_json::json!({
            "viewer": "studio-viewer",
            "framework": "egui/eframe 0.38.1",
            "choice_basis": "docs/reports/m1-viewer-choice.md (M1-11): Jian evidence insufficient; egui/eframe baseline",
            "started_unix": self.started_unix,
            "font_cjk": self.font_cjk,
            "endpoint": self.endpoint,
            "session_id": self.config.session_id,
            "connect_count": self.reconnects,
            "connect_ms": self.connect_ms,
            "connect_samples_ms": self.connect_samples_ms,
            "reconnect_count": self.reconnects.saturating_sub(1),
            "disconnect_count": self.disconnect_count,
            "reconnect_delay_ms": self.reconnect_delay_ms,
            "frames_since_connect": self.frames_since_connect,
            "frames_after_reconnect": self.frames_after_reconnect,
            "connection_uptime_ms": self.client.as_ref().map(|c| c.mailbox().stats().received).map(|_| self.started.elapsed().as_secs_f64()*1000.0),
            "first_state_ms": self.first_state.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "first_frame_ms": self.first_frame.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "first_input_ms": self.first_input.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "frames_shown": self.frames_shown,
            "frames_failed": self.frames_failed,
            "frame_decode_avg_ms": decode_avg,
            "frame_time_ms": {"median": median, "p95": p95, "samples": self.frame_time_samples},
            "slow_ms": self.config.slow_ms,
            "paused": self.paused,
            "view_pref": self.view_pref.label(),
            "mailbox": stats.map(|s| serde_json::json!({
                "received": s.received, "skipped": s.skipped, "state_events": s.state_events,
                "frame_events": s.frame_events, "fault_events": s.fault_events,
                "last_seq": s.last_seq, "out_of_order": s.out_of_order, "closed": s.closed,
            })),
            "last_state": state,
            "last_fault": self.last_fault,
            "connect_error": self.connect_error,
            "note": "Observer window subscribes to an existing studiod session only; no open/motion/stop is sent. Frame events carry a local PNG path, not a streaming pixel transport; decode/upload costs are measured separately. Not a substitute for M1-07/M1-09 real acceptance.",
        });
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(
            path,
            serde_json::to_string_pretty(&metrics).expect("serialize metrics"),
        );
    }
}

fn median_p95(samples: &[f64]) -> (f64, f64) {
    if samples.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    let mut s = samples.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let median = s[s.len() / 2];
    let p95 = s[((s.len() as f64 * 0.95).ceil() as usize).min(s.len() - 1)];
    (median, p95)
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        if let Some(last) = self.last_ui_tick {
            self.frame_time_samples
                .push(now.duration_since(last).as_secs_f64() * 1000.0);
        }
        self.last_ui_tick = Some(now);
        if self.config.slow_ms > 0 {
            std::thread::sleep(Duration::from_millis(self.config.slow_ms));
        }

        if self.screen == Screen::Observe {
            // poll_client 需要 ctx 来上传纹理；用 ui.ctx().clone()。
            let ctx = ui.ctx().clone();
            self.poll_client(&ctx);
            self.poll_data();
        }

        match self.screen {
            Screen::FirstRun => self.render_first_run(ui),
            Screen::Observe => self.render_observe(ui),
        }

        // 面板弹出独立窗口由 egui_dock 的窗口表面驱动，无需 secondary viewport 桥接。
        self.maybe_close(ui.ctx());
        ui.ctx().request_repaint();
    }

    fn on_exit(&mut self) {
        self.write_metrics();
    }
}
