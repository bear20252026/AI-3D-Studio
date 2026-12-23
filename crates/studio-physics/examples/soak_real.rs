//! Phase 3 真实 ThreadFit FFI soak / 基准。
//!
//! 与 `soak.rs`（离线 `MockSolver` 推演）不同，本示例走真实上游 C++ 求解器：
//! 加载 build.rs 编译出的原生共享库 → `fit_open` 打开真实轮廓资产 → 反复
//! `fit_step` 并回读 `fit_xyz`/`fit_motion`/`fit_stats`，逐帧采集有限值、
//! 峰值速度、运动视图能量、位置边界、帧间位移与接触/自碰撞标量。
//!
//! 用法：
//! ```sh
//! TF_SOAK_SECONDS=90 cargo run -p studio-physics --example soak_real --release
//! TF_PROFILE=/path/to/profile.bin TF_SOAK_TICKS=1800 cargo run -p studio-physics --example soak_real
//! ```
//!
//! 环境变量：
//! - `TF_PROFILE`：轮廓资产路径（gzip 压缩 `.bin` 或原始 `DRF3` 字节均可；
//!   缺省使用 vendored AC03 示例资产，仅供本地研究，不随包分发）。
//! - `TF_SOAK_SECONDS`：soak 时长（秒），默认 90。
//! - `TF_SOAK_TICKS`：固定 tick 数；设置后优先于时长。
//! - `TF_SLEEP_STEPS`：逐片 CPU sleep 稳定 tick 数（0 关闭，默认 0）。
//! - `TF_SOAK_WIND`：可选风源速度（米/秒，沿 +Z），0 关闭（默认 0）。
//!
//! 阻塞语义：原生库缺失/加载失败/符号缺失，或轮廓资产缺失时，本示例不回填
//! 占位几何，输出标明实际路径与阻塞原因并以非零退出码结束。

use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use studio_physics::{
    FitPoint, FitWind, NativeStatus, PhysicsConfig, PhysicsRuntime, RunAccumulator, StepCommand,
};

const FALLBACK_PROFILE_REL: &str = "../../vendor/ThreadFit/examples/ac03/sample/data/\
     872532c29d0cd9c80c3e73d8eaaec376a06d1d3e115022bb226b49188c460934.bin";

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * q).round() as usize;
    sorted[idx]
}

fn resolve_profile() -> Result<PathBuf, String> {
    if let Some(p) = std::env::var("TF_PROFILE").ok().filter(|v| !v.is_empty()) {
        let p = PathBuf::from(p);
        if !p.exists() {
            return Err(format!("TF_PROFILE 指定的资产不存在：{}", p.display()));
        }
        return Ok(p);
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let p = manifest.join(FALLBACK_PROFILE_REL);
    if !p.exists() {
        return Err(format!(
            "缺省示例轮廓资产不存在：{}（可用 TF_PROFILE 指定）",
            p.display()
        ));
    }
    Ok(p)
}

fn read_profile(path: &PathBuf) -> Result<Vec<u8>, String> {
    let raw = std::fs::read(path).map_err(|e| format!("读取轮廓资产失败：{e}"))?;
    // AC03 示例资产在磁盘上为 gzip 压缩；上游 `fit_open` 接收解压后的 DRF3 字节。
    if raw.len() >= 2 && raw[0] == 0x1f && raw[1] == 0x8b {
        let mut decoder = flate2::read::GzDecoder::new(&raw[..]);
        let mut out = Vec::with_capacity(raw.len());
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("gzip 解压轮廓失败：{e}"))?;
        Ok(out)
    } else {
        Ok(raw)
    }
}

struct Latencies {
    submit: Vec<f64>,
    publish: Vec<f64>,
}

impl Latencies {
    fn new() -> Self {
        Self {
            submit: Vec::new(),
            publish: Vec::new(),
        }
    }

    fn report(&self) -> (f64, f64, f64, f64, f64, f64) {
        let mut s = self.submit.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mut p = self.publish.clone();
        p.sort_by(|a, b| a.partial_cmp(b).unwrap());
        (
            percentile(&s, 0.50),
            percentile(&s, 0.95),
            s.last().copied().unwrap_or(0.0),
            percentile(&p, 0.50),
            percentile(&p, 0.95),
            p.last().copied().unwrap_or(0.0),
        )
    }
}

fn main() {
    let seconds: f64 = std::env::var("TF_SOAK_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(90.0);
    let ticks: Option<u64> = std::env::var("TF_SOAK_TICKS")
        .ok()
        .and_then(|v| v.parse().ok());
    let sleep_steps: i32 = std::env::var("TF_SLEEP_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    // 可选风源（米/秒，沿 +Z）；0 关闭。缺省 idle 参考姿态，不施加外部风载。
    let wind_mps: f32 = std::env::var("TF_SOAK_WIND")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);

    let profile_path = match resolve_profile() {
        Ok(p) => p,
        Err(reason) => {
            println!(
                "{{\"path\":\"native_unavailable\",\"native\":false,\"reason\":{reason_json}}}",
                reason_json = json_escape(&reason)
            );
            std::process::exit(3);
        }
    };
    let profile = match read_profile(&profile_path) {
        Ok(b) => b,
        Err(reason) => {
            println!(
                "{{\"path\":\"native_unavailable\",\"native\":false,\"reason\":{reason_json}}}",
                reason_json = json_escape(&reason)
            );
            std::process::exit(3);
        }
    };

    let config = PhysicsConfig {
        sleep_quiet_steps: sleep_steps,
        ..PhysicsConfig::default()
    };

    let mut runtime = match PhysicsRuntime::open(&profile, &config) {
        Ok(rt) => rt,
        Err(e) => {
            let reason = format!("原生 ThreadFit 路径不可用：{e}");
            println!(
                "{{\"path\":\"native_unavailable\",\"native\":false,\"reason\":{reason_json}}}",
                reason_json = json_escape(&reason)
            );
            std::process::exit(2);
        }
    };

    let path = runtime.solver_path().clone();
    let parts = runtime.parts();
    let mut acc = RunAccumulator::new();
    let mut lat = Latencies::new();
    let mut last_seq = 0u64;
    let mut solver_errors = 0u64;
    let winds: Vec<FitWind> = if wind_mps > 0.0 {
        vec![FitWind {
            velocity: FitPoint::new(0.0, 0.0, wind_mps),
            gradient: FitPoint::default(),
            bias: 1.0,
        }]
    } else {
        Vec::new()
    };

    let start = Instant::now();
    let deadline = start + Duration::from_secs_f64(seconds);
    let mut tick = 0u64;

    loop {
        if let Some(limit) = ticks {
            if tick >= limit {
                break;
            }
        } else if Instant::now() >= deadline {
            break;
        }
        tick += 1;

        let t0 = Instant::now();
        if runtime.step(StepCommand::default(), winds.clone()).is_err() {
            solver_errors += 1;
            continue;
        }
        lat.submit.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        let frame: Option<_> = loop {
            if let Some(f) = runtime.latest_frame() {
                if f.seq > last_seq {
                    break Some(f);
                }
            }
            if t1.elapsed() > Duration::from_secs(2) {
                solver_errors += 1;
                break None;
            }
            std::thread::sleep(Duration::from_micros(200));
        };
        lat.publish.push(t1.elapsed().as_secs_f64() * 1000.0);

        match frame {
            Some(f) => {
                last_seq = f.seq;
                acc.observe(&f);
            }
            None => continue,
        }
        if runtime.take_error().is_some() {
            solver_errors += 1;
        }
    }

    let elapsed = start.elapsed().as_secs_f64();
    let (sp50, sp95, smax, pp50, pp95, pmax) = lat.report();
    let status = match runtime.native_status() {
        NativeStatus::Available { library, .. } => library.clone(),
        NativeStatus::Unavailable { .. } => String::from(""),
    };

    let report = format!(
        "{{\"path\":{path_json},\"native\":{native},\"description\":{desc_json},\
         \"library\":{lib_json},\"parts\":{parts},\"vertices\":{vertices},\
         \"frames\":{frames},\"finite_frames\":{finite},\"non_finite_total\":{nf},\
         \"solver_errors\":{errs},\"elapsed_sec\":{elapsed:.4},\"fps\":{fps:.3},\
         \"max_speed\":{ms:.6},\"energy_mean\":{em:.6},\"energy_peak\":{ep:.6},\
         \"max_position\":{mp:.6},\"max_delta\":{md:.6},\
         \"contact_events\":{ce},\"self_events\":{se},\"contact_depth\":{cd:.6},\
         \"self_depth\":{sd:.6},\"submit_ms_p50\":{sp50:.4},\"submit_ms_p95\":{sp95:.4},\
         \"submit_ms_max\":{smax:.4},\"publish_ms_p50\":{pp50:.4},\"publish_ms_p95\":{pp95:.4},\
         \"publish_ms_max\":{pmax:.4},\"profile_path\":{pp_json},\"profile_bytes\":{pb},\
         \"sleep_steps\":{sleep},\"wind_mps\":{wind:.3}}}",
        path_json = json_escape(path.label()),
        native = path.is_native(),
        desc_json = json_escape(&path.describe()),
        lib_json = json_escape(&status),
        parts = parts,
        vertices = acc.vertices(),
        frames = acc.frames(),
        finite = acc.finite_frames(),
        nf = acc.non_finite_total(),
        errs = solver_errors,
        fps = acc.fps(Duration::from_secs_f64(elapsed)),
        ms = acc.max_speed(),
        em = acc.energy_mean(),
        ep = acc.energy_peak(),
        mp = acc.max_position(),
        md = acc.max_delta(),
        ce = acc.contact_events(),
        se = acc.self_events(),
        cd = acc.contact_depth(),
        sd = acc.self_depth(),
        pp_json = json_escape(&profile_path.display().to_string()),
        pb = profile.len(),
        sleep = sleep_steps,
        wind = wind_mps,
    );
    println!("{report}");

    runtime.shutdown();
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
