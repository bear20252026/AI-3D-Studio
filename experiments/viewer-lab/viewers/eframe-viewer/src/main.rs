//! M1-11 egui / eframe baseline offline viewer (Issue #11).
//!
//! Consumes the shared offline frames in `experiments/viewer-lab/shared/`
//! under the same protocol as the Jian viewer. This is a window-display /
//! fidelity / lifecycle experiment only; it is NOT character motion, real
//! runtime framerate, or A1-A6 acceptance evidence.
//!
//! CLI:
//!   --shared <dir>      shared input directory (contains manifest.json)
//!   --metrics <file>    write metrics JSON here on exit
//!   --slow <ms>         injected per-frame slow-consumer delay (0 = off)
//!   --duration <sec>    auto-close after N seconds (0 = stay open)

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use serde::Deserialize;

#[derive(Debug, Deserialize, Clone)]
struct FrameMeta {
    id: String,
    index: usize,
    timestamp: String,
    stage: String,
    action: String,
    frameCounter: u64,
    dropped: bool,
    width: u32,
    height: u32,
    rgbaFile: String,
}

#[derive(Debug, Deserialize)]
struct Manifest {
    frames: Vec<FrameMeta>,
}

struct App {
    shared_dir: PathBuf,
    metrics_path: Option<PathBuf>,
    slow_ms: u64,
    duration: Option<f64>,
    started: Instant,
    first_interactive: Option<Instant>,
    first_frame: Option<Instant>,
    first_input: Option<Instant>,
    frame_times: Vec<f64>,
    last_frame_instant: Option<Instant>,
    metas: Vec<FrameMeta>,
    handles: Vec<egui::TextureHandle>,
    current: usize,
    paused: bool,
    original_size: bool,
    font_cjk: String,
    started_at_unix: f64,
}

fn parse_args() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut args = std::env::args().skip(1);
    while let Some(k) = args.next() {
        match k.as_str() {
            "--shared" => {
                if let Some(v) = args.next() {
                    out.insert("shared".into(), v);
                }
            }
            "--metrics" => {
                if let Some(v) = args.next() {
                    out.insert("metrics".into(), v);
                }
            }
            "--slow" => {
                if let Some(v) = args.next() {
                    out.insert("slow".into(), v);
                }
            }
            "--duration" => {
                if let Some(v) = args.next() {
                    out.insert("duration".into(), v);
                }
            }
            other => {
                out.insert(other.trim_start_matches('-').to_string(), String::new());
            }
        }
    }
    out
}

fn load_frames(
    ctx: &egui::Context,
    shared_dir: &Path,
) -> (Vec<FrameMeta>, Vec<egui::TextureHandle>) {
    let manifest_path = shared_dir.join("manifest.json");
    let manifest: Manifest =
        serde_json::from_slice(&std::fs::read(&manifest_path).expect("read manifest.json"))
            .expect("parse manifest.json");
    let mut metas = Vec::new();
    let mut handles = Vec::new();
    for meta in manifest.frames {
        let rgba_path = shared_dir.join(&meta.rgbaFile);
        let rgba = std::fs::read(&rgba_path).expect("read rgba frame");
        let expected = (meta.width as usize) * (meta.height as usize) * 4;
        assert_eq!(rgba.len(), expected, "rgba size mismatch for {}", meta.id);
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [meta.width as usize, meta.height as usize],
            &rgba,
        );
        let handle = ctx.load_texture(meta.id.clone(), image, egui::TextureOptions::NEAREST);
        metas.push(meta);
        handles.push(handle);
    }
    (metas, handles)
}

fn install_cjk_font(ctx: &egui::Context) -> String {
    let candidates = [
        "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/Kaiti.ttf",
    ];
    let mut fonts = egui::FontDefinitions::default();
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let data = egui::FontData::from_owned(bytes);
            fonts.font_data.insert("cjk".to_string(), data.into());
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_string());
            ctx.set_fonts(fonts);
            return path.to_string();
        }
    }
    "missing".to_string()
}

impl App {
    fn current(&self) -> &FrameMeta {
        &self.metas[self.current]
    }

    fn record_frame_time(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_frame_instant {
            self.frame_times.push(now.duration_since(last).as_secs_f64() * 1000.0);
        }
        self.last_frame_instant = Some(now);
    }

    fn maybe_close(&mut self, ctx: &egui::Context) {
        if let Some(secs) = self.duration {
            if self.started.elapsed().as_secs_f64() >= secs {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.first_frame.is_none() {
            self.first_frame = Some(Instant::now());
        }
        self.record_frame_time();

        if self.slow_ms > 0 {
            std::thread::sleep(Duration::from_millis(self.slow_ms));
        }

        egui::Panel::top("status").show(ui, |ui| {
            ui.horizontal(|ui| {
                let cur = self.current();
                ui.heading("egui/eframe 基线观察窗口");
                ui.separator();
                ui.label(format!("时间戳：{}", cur.timestamp));
                ui.label(format!("阶段：{}", cur.stage));
                ui.label(format!("动作：{}", cur.action));
                ui.label(format!("帧计数：{}", cur.frameCounter));
                ui.label(format!("丢帧：{}", if cur.dropped { "是" } else { "否" }));
                ui.label(format!("状态：{}", if self.paused { "已暂停" } else { "运行中" }));
            });
            ui.horizontal(|ui| {
                if ui
                    .button(if self.paused { "继续" } else { "暂停" })
                    .clicked()
                {
                    self.first_input.get_or_insert(Instant::now());
                    self.paused = !self.paused;
                }
                if ui
                    .button(if self.original_size { "适应窗口" } else { "1:1 原尺寸" })
                    .clicked()
                {
                    self.first_input.get_or_insert(Instant::now());
                    self.original_size = !self.original_size;
                }
                if ui.button("下一帧").clicked() {
                    self.first_input.get_or_insert(Instant::now());
                    if !self.metas.is_empty() {
                        self.current = (self.current + 1) % self.metas.len();
                    }
                }
                if ui.button("退出").clicked() {
                    self.first_input.get_or_insert(Instant::now());
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            let cur = self.current();
            let handle = &self.handles[self.current];
            let image =
                egui::Image::from_texture(egui::load::SizedTexture::from_handle(handle));
            let image = if self.original_size {
                image.fit_to_original_size(1.0)
            } else {
                image.fit_to_fraction(egui::Vec2::splat(1.0))
            };
            ui.add(image);
            ui.label(format!(
                "内容区：{}×{}（离线对照帧，非运动/帧率证据）",
                cur.width, cur.height
            ));
        });

        self.maybe_close(ui.ctx());
        ui.ctx().request_repaint();
    }

    fn on_exit(&mut self) {
        self.write_metrics();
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

impl App {
    fn write_metrics(&self) {
        let Some(path) = &self.metrics_path else {
            return;
        };
        let (median, p95) = median_p95(&self.frame_times);
        let metrics = serde_json::json!({
            "viewer": "eframe",
            "started_unix": self.started_at_unix,
            "first_interactive_ms": self.first_interactive.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "first_frame_ms": self.first_frame.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "first_input_ms": self.first_input.map(|t| t.duration_since(self.started).as_secs_f64()*1000.0),
            "frame_count": self.frame_times.len(),
            "frame_time_ms": {"median": median, "p95": p95, "samples": self.frame_times},
            "slow_ms": self.slow_ms,
            "paused": self.paused,
            "frame_index": self.current,
            "frame_ids": self.metas.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
            "font_cjk": self.font_cjk,
            "note": "offline comparison frames only; not motion, runtime framerate, or A1-A6 evidence",
        });
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(path, serde_json::to_string_pretty(&metrics).expect("serialize metrics"))
            .expect("write metrics");
    }
}

fn main() -> Result<(), eframe::Error> {
    let args = parse_args();
    let shared_dir = PathBuf::from(args.get("shared").cloned().unwrap_or_else(|| {
        "../../shared".to_string()
    }));
    let metrics_path = args.get("metrics").map(PathBuf::from);
    let slow_ms: u64 = args.get("slow").and_then(|v| v.parse().ok()).unwrap_or(0);
    let duration: Option<f64> = args
        .get("duration")
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|&d| d > 0.0);
    let started = Instant::now();
    let started_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("M1-11 egui/eframe 基线观察窗口")
            .with_inner_size(egui::Vec2::new(1280.0, 900.0)),
        ..Default::default()
    };

    eframe::run_native(
        "m1-11-eframe-viewer",
        native_options,
        Box::new(|cc| {
            let ctx = cc.egui_ctx.clone();
            let font_cjk = install_cjk_font(&ctx);
            let (metas, handles) = load_frames(&ctx, &shared_dir);
            let app = App {
                shared_dir,
                metrics_path,
                slow_ms,
                duration,
                started,
                first_interactive: Some(Instant::now()),
                first_frame: None,
                first_input: None,
                frame_times: Vec::new(),
                last_frame_instant: None,
                metas,
                handles,
                current: 0,
                paused: false,
                original_size: true,
                font_cjk,
                started_at_unix: started_unix,
            };
            Ok(Box::new(app))
        }),
    )
}
