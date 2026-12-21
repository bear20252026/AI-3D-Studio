//! M1-11 Jian minimal offline viewer (Issue #11).
//!
//! Uses the pinned `vendor/jian` host/runtime to open a real OS window and
//! display one shared offline comparison frame with Chinese status labels.
//! Offline window-display experiment only; NOT motion, runtime framerate, or
//! A1-A6 evidence.
//!
//! If the Jian host cannot build or open a window in this environment, the
//! real build/run output is preserved in evidence/ and the minimal blocker
//! is recorded in docs/reports/m1-viewer-choice.md — no fake window result.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use jian_core::Runtime;
use jian_host_desktop::host::HostConfig;
use jian_host_desktop::DesktopHost;
use jian_ops_schema::load_str;

#[derive(Default)]
struct Metrics {
    first_interactive: Option<Instant>,
    first_frame: Option<Instant>,
    frame_times: Vec<f64>,
    last: Option<Instant>,
    frames_written: u64,
}

fn parse_flag(args: &[String], name: &str) -> Option<String> {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == name {
            return iter.next().cloned();
        }
    }
    None
}

fn build_doc_json(shared_dir: &PathBuf) -> String {
    let png_path = shared_dir.join("frames/frame-001.png");
    let png = std::fs::read(&png_path).expect("read frame-001.png");
    let data_url = format!("data:image/png;base64,{}", B64.encode(&png));

    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(shared_dir.join("frames/frame-001.json")).expect("read meta"))
            .expect("parse frame meta");

    let status = format!(
        "时间戳：{}　阶段：{}　动作：{}　帧计数：{}　丢帧：{}",
        meta["timestamp"].as_str().unwrap_or(""),
        meta["stage"].as_str().unwrap_or(""),
        meta["action"].as_str().unwrap_or(""),
        meta["frameCounter"].as_u64().unwrap_or(0),
        meta["dropped"].as_bool().unwrap_or(false),
    );

    let doc = serde_json::json!({
        "formatVersion": "1.0",
        "version": "1.0.0",
        "id": "m1-11-jian-viewer",
        "app": {
            "name": "M1-11 Jian 观察窗口",
            "version": "0.1.0",
            "id": "m1-11-jian-viewer"
        },
        "children": [
            {
                "type": "frame",
                "id": "root",
                "width": 1280,
                "height": 900,
                "x": 0,
                "y": 0,
                "fill": [{ "type": "solid", "color": "#f5f7fa" }],
                "children": [
                    {
                        "type": "text",
                        "id": "title",
                        "x": 24,
                        "y": 20,
                        "width": 1200,
                        "height": 40,
                        "content": "M1-11 Jian 最小观察窗口（离线对照帧）",
                        "fontSize": 24,
                        "fontWeight": 700,
                        "fill": [{ "type": "solid", "color": "#102a43" }]
                    },
                    {
                        "type": "text",
                        "id": "status",
                        "x": 24,
                        "y": 70,
                        "width": 1200,
                        "height": 32,
                        "content": status,
                        "fontSize": 16,
                        "fill": [{ "type": "solid", "color": "#243b53" }]
                    },
                    {
                        "type": "image",
                        "id": "frame",
                        "x": 24,
                        "y": 120,
                        "width": 800,
                        "height": 600,
                        "src": data_url,
                        "objectFit": "fit"
                    }
                ]
            }
        ]
    });
    serde_json::to_string_pretty(&doc).expect("serialize doc")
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

fn dump_metrics(metrics: &Metrics, started: Instant, out: &Option<PathBuf>, viewer: &str) {
    let Some(path) = out else { return };
    let (median, p95) = median_p95(&metrics.frame_times);
    let json = serde_json::json!({
        "viewer": viewer,
        "first_interactive_ms": metrics.first_interactive.map(|t| t.duration_since(started).as_secs_f64()*1000.0),
        "first_frame_ms": metrics.first_frame.map(|t| t.duration_since(started).as_secs_f64()*1000.0),
        "first_input_ms": serde_json::Value::Null,
        "frame_count": metrics.frame_times.len(),
        "frame_time_ms": {"median": median, "p95": p95, "samples": metrics.frame_times},
        "frames_written": metrics.frames_written,
        "note": "offline comparison frames only; not motion, runtime framerate, or A1-A6 evidence",
    });
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::to_string_pretty(&json).expect("serialize"));
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let shared_dir = PathBuf::from(
        parse_flag(&args, "--shared").unwrap_or_else(|| "../../shared".to_string()),
    );
    let metrics_path = parse_flag(&args, "--metrics").map(PathBuf::from);

    let started = Instant::now();
    let doc_json = build_doc_json(&shared_dir);
    let schema = load_str(&doc_json)
        .map_err(|e| format!("parse generated .op document: {e:?}"))?
        .value;

    let mut rt = Runtime::new_from_document_with_viewport(schema, (1280.0, 900.0))
        .map_err(|e| format!("build Jian runtime: {e:?}"))?;
    rt.build_layout((1280.0, 900.0))
        .map_err(|e| format!("Jian layout: {e:?}"))?;
    rt.rebuild_spatial();

    let metrics = Arc::new(Mutex::new(Metrics {
        first_interactive: Some(Instant::now()),
        ..Default::default()
    }));

    {
        let fh_metrics = metrics.clone();
        let sh_metrics = metrics.clone();
        let started_marker = started;
        let out = metrics_path.clone();
        let out_sh = metrics_path.clone();
        let mut host = DesktopHost::with_config(
            rt,
            HostConfig {
                title: "M1-11 Jian 观察窗口".to_string(),
                initial_size: jian_core::geometry::size(1280.0, 900.0),
                menu: None,
                icon: None,
                fullscreen: false,
                dpi_override: None,
                debug_overlay: false,
            },
        )
        .with_frame_hook(Box::new(move |_rt: &mut Runtime| {
            let now = Instant::now();
            let mut m = fh_metrics.lock().unwrap();
            if m.first_frame.is_none() {
                m.first_frame = Some(now);
            }
            if let Some(last) = m.last {
                m.frame_times.push(now.duration_since(last).as_secs_f64() * 1000.0);
            }
            m.last = Some(now);
            m.frames_written += 1;
            if m.frames_written % 5 == 0 {
                dump_metrics(&m, started_marker, &out, "jian");
            }
        }));

        host = host.with_shutdown_hook(Box::new(move |_rt: &mut Runtime| {
            let m = sh_metrics.lock().unwrap();
            dump_metrics(&m, started, &out_sh, "jian");
        }));

        host.run().map_err(|e| format!("Jian host run: {e:?}"))?;
    }

    // Final snapshot in case the shutdown hook was not reached.
    let m = metrics.lock().unwrap();
    dump_metrics(&m, started, &metrics_path, "jian");
    Ok(())
}
