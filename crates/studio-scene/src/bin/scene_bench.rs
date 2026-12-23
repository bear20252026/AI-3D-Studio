//! `studio-scene` 可重复加载基准：冷加载 / 暖缓存加载耗时与峰值 RSS。
//!
//! 用法（release，建议 `CARGO_BUILD_JOBS=1`）：
//! ```bash
//! cargo run --release -p studio-scene --bin studio-scene-bench -- \
//!     --input ../../output/Lilia-Contact.humanoit --iters 3
//! ```
//!
//! 输出人类可读摘要 + 可选 JSON（`--json-out path`）。门限：冷 < 3000ms、暖 < 500ms、
//! 峰值 RSS < 1500MB；未达标如实标注，不修改测量值。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::Parser;
use studio_scene::{load_humanoit, CacheOptions, SceneDocument};

#[derive(Parser, Debug)]
#[command(name = "studio-scene-bench")]
struct Args {
    /// 输入场景文件（.humanoit / .glb / .gltf / .usda ...）。
    #[arg(long, default_value = "../../output/Lilia-Contact.humanoit")]
    input: PathBuf,
    /// 缓存目录；默认临时目录。
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    /// 每轮重复次数（取中位数）。
    #[arg(long, default_value_t = 3)]
    iters: usize,
    /// 写 JSON 结果到该路径。
    #[arg(long)]
    json_out: Option<PathBuf>,
}

fn peak_rss_mb() -> f64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb: f64 = rest
                .split_whitespace()
                .next()
                .and_then(|s| s.parse().ok())
                .unwrap_or(0.0);
            return kb / 1024.0;
        }
    }
    0.0
}

fn median_ms(times: &[Duration]) -> f64 {
    let mut ms: Vec<f64> = times.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    ms[ms.len() / 2]
}

fn load(opts: &CacheOptions, path: &Path) -> Result<(SceneDocument, Duration), String> {
    let start = Instant::now();
    let doc = load_humanoit(path, opts, &mut |_| {}).map_err(|e| e.to_string())?;
    Ok((doc, start.elapsed()))
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    let iters = args.iters.max(1);

    // —— 冷加载：禁用缓存，每次都从原归档读取 + 解析。——
    let cold_opts = CacheOptions {
        enabled: false,
        ..Default::default()
    };
    let mut cold_times = Vec::with_capacity(iters);
    let mut cold_doc: Option<SceneDocument> = None;
    let rss_before = peak_rss_mb();
    for _ in 0..iters {
        let (doc, elapsed) = load(&cold_opts, &args.input)?;
        cold_times.push(elapsed);
        cold_doc = Some(doc);
    }
    let rss_cold = peak_rss_mb();
    let cold_median = median_ms(&cold_times);

    // —— 暖加载：先填充缓存，随后命中缓存读取。——
    let warm_opts = CacheOptions {
        enabled: true,
        cache_dir: args.cache_dir.clone(),
        ..Default::default()
    };
    // 预热（填充缓存），不计入暖加载样本。
    let _ = load(&warm_opts, &args.input)?;
    let mut warm_times = Vec::with_capacity(iters);
    for _ in 0..iters {
        let (_doc, elapsed) = load(&warm_opts, &args.input)?;
        warm_times.push(elapsed);
    }
    let rss_warm = peak_rss_mb();
    let warm_median = median_ms(&warm_times);

    let doc = cold_doc.expect("cold document");
    let result = serde_json::json!({
        "input": args.input.to_string_lossy(),
        "iters": iters,
        "cold": {
            "median_ms": cold_median,
            "samples_ms": cold_times.iter().map(|d| d.as_secs_f64() * 1000.0).collect::<Vec<_>>(),
            "peak_rss_mb": rss_cold,
            "rss_before_mb": rss_before,
        },
        "warm": {
            "median_ms": warm_median,
            "samples_ms": warm_times.iter().map(|d| d.as_secs_f64() * 1000.0).collect::<Vec<_>>(),
            "peak_rss_mb": rss_warm,
        },
        "scene": {
            "meshes": doc.mesh_count(),
            "vertices": doc.vertex_count(),
            "triangles": doc.triangle_count(),
            "materials": doc.materials.len(),
            "attachments": doc.attachments.len(),
        },
        "gates": {
            "cold_lt_3000ms": cold_median < 3000.0,
            "warm_lt_500ms": warm_median < 500.0,
            "peak_rss_lt_1500mb": rss_cold < 1500.0,
        },
        "note": "测量在本机 Linux release 构建完成；数值仅代表该环境。加载过程不启动浏览器或 worker 子进程。",
    });

    println!("=== studio-scene load benchmark ===");
    println!("input: {}", args.input.display());
    println!(
        "cold median: {:.3} ms (samples: {:?})",
        cold_median,
        cold_times
            .iter()
            .map(|d| (d.as_secs_f64() * 1000.0).round())
            .collect::<Vec<_>>()
    );
    println!(
        "warm median: {:.3} ms (samples: {:?})",
        warm_median,
        warm_times
            .iter()
            .map(|d| (d.as_secs_f64() * 1000.0).round())
            .collect::<Vec<_>>()
    );
    println!(
        "peak RSS cold: {:.1} MB (before {:.1} MB), warm: {:.1} MB",
        rss_cold, rss_before, rss_warm
    );
    println!(
        "scene: {} meshes / {} vertices / {} triangles / {} materials / {} attachments",
        doc.mesh_count(),
        doc.vertex_count(),
        doc.triangle_count(),
        doc.materials.len(),
        doc.attachments.len()
    );
    println!(
        "gates: cold<3000ms={} warm<500ms={} rss<1500mb={}",
        result["gates"]["cold_lt_3000ms"],
        result["gates"]["warm_lt_500ms"],
        result["gates"]["peak_rss_lt_1500mb"]
    );

    if let Some(out) = args.json_out {
        std::fs::write(
            &out,
            serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("写 JSON 失败: {e}"))?;
        println!("JSON 结果: {}", out.display());
    }
    Ok(())
}
