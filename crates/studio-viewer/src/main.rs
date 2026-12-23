//! `studio-viewer`：M1-08 原生观察窗口入口（egui / eframe 基线）。
//!
//! 只订阅既有 studiod 会话；不发送 open / motion / capture / stop。

use std::path::PathBuf;

use studio_viewer::{ViewerApp, ViewerConfig};

fn usage() -> &'static str {
    "用法: studio-viewer [--endpoint <ipc>] [--discovery <instance.json>] [--session <id>]\n\
       [--skip-first-run] [--duration <sec>] [--metrics <file>] [--slow <ms>]\n\
       [--offline-frame <png>] [--state-dir <dir>] [--no-auto-reconnect]\n\
       \n\
       环境变量：STUDIO_VIEWER_ENDPOINT / STUDIO_VIEWER_DISCOVERY / STUDIO_VIEWER_SESSION /\n\
       STUDIO_VIEWER_STATE_DIR 作为对应参数缺省值。"
}

fn parse(config: &mut ViewerConfig) -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut take = |name: &str| -> Result<String, String> {
            args.next().ok_or_else(|| format!("参数 {name} 缺少取值"))
        };
        match arg.as_str() {
            "-h" | "--help" => {
                println!("{}", usage());
                std::process::exit(0);
            }
            "--endpoint" => config.endpoint = Some(take("--endpoint")?),
            "--discovery" => config.discovery = Some(PathBuf::from(take("--discovery")?)),
            "--session" => config.session_id = take("--session")?,
            "--skip-first-run" => config.skip_first_run = true,
            "--no-auto-reconnect" => config.auto_reconnect = false,
            "--duration" => {
                let v = take("--duration")?;
                let secs: f64 = v.parse().map_err(|_| format!("--duration 不是数字: {v}"))?;
                config.duration_secs = if secs > 0.0 { Some(secs) } else { None };
            }
            "--metrics" => config.metrics_path = Some(PathBuf::from(take("--metrics")?)),
            "--slow" => {
                let v = take("--slow")?;
                config.slow_ms = v.parse().map_err(|_| format!("--slow 不是整数: {v}"))?;
            }
            "--offline-frame" => {
                config.offline_frame = Some(PathBuf::from(take("--offline-frame")?))
            }
            "--state-dir" => config.state_dir = Some(PathBuf::from(take("--state-dir")?)),
            other => return Err(format!("未知参数: {other}\n{}", usage())),
        }
    }
    if config.endpoint.is_none() {
        config.endpoint = std::env::var("STUDIO_VIEWER_ENDPOINT").ok();
    }
    if config.discovery.is_none() {
        config.discovery = std::env::var("STUDIO_VIEWER_DISCOVERY")
            .ok()
            .map(PathBuf::from);
    }
    if config.session_id == "s1" {
        if let Ok(s) = std::env::var("STUDIO_VIEWER_SESSION") {
            if !s.trim().is_empty() {
                config.session_id = s;
            }
        }
    }
    if config.state_dir.is_none() {
        config.state_dir = std::env::var("STUDIO_VIEWER_STATE_DIR")
            .ok()
            .map(PathBuf::from);
    }
    Ok(())
}

fn main() {
    let mut config = ViewerConfig::default();
    if let Err(e) = parse(&mut config) {
        eprintln!("studio-viewer: {e}");
        std::process::exit(2);
    }
    let native_options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("AI-3D-Studio 观察窗口 · egui/eframe 基线")
            .with_inner_size(eframe::egui::Vec2::new(1280.0, 900.0)),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "studio-viewer",
        native_options,
        Box::new(move |cc| Ok(Box::new(ViewerApp::new(cc, config)))),
    ) {
        eprintln!("studio-viewer: 窗口运行失败: {e}");
        std::process::exit(1);
    }
}
