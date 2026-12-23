//! Phase 3 物理层短版 soak / 基准。
//!
//! 用法：
//! ```sh
//! SOAK_TICKS=600 cargo run -p studio-physics --example soak
//! ```
//!
//! 说明：当前仓库未随附上游 `compile_outfit` 产出的 `.bytes` 物理资产，因此本
//! soak 走测试用 `MockSolver`，验证专用物理线程、三缓冲交接、热力图与 sleep
//! 诊断在重复负载下的稳定性与延迟；不代表真实 ThreadFit 布料求解性能。
//! 30 分钟长稳需在 BEAR Windows / macOS 原生环境接真实资产后复测。

use std::time::{Duration, Instant};

use studio_physics::mock::MockSolver;
use studio_physics::{NativeStatus, PhysicsRuntime, Solver, SolverPath, StepCommand};

fn percentile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * q).round() as usize;
    sorted[idx]
}

fn main() {
    let ticks: u64 = std::env::var("SOAK_TICKS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(600);
    let sleep_steps: i32 = std::env::var("SOAK_SLEEP_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let solver = MockSolver::new(2, 32, vec![Some(false), Some(true)]);
    let parts = solver.parts();
    let status = NativeStatus::Unavailable {
        reason: "soak 使用 MockSolver，未加载原生库".to_string(),
    };
    let path = SolverPath::FallbackMock {
        reason: "soak 使用 MockSolver，未加载原生库".to_string(),
    };
    let mut runtime = PhysicsRuntime::with_solver_and_path(Box::new(solver), status, path, parts);

    if sleep_steps > 0 {
        runtime.set_local_sleep(sleep_steps).unwrap();
    }

    let mut submit_ms: Vec<f64> = Vec::with_capacity(ticks as usize);
    let mut publish_ms: Vec<f64> = Vec::with_capacity(ticks as usize);
    let mut published: u64 = 0;
    let mut finite_ok = true;

    let start = Instant::now();
    for _ in 0..ticks {
        let t0 = Instant::now();
        runtime.step(StepCommand::default(), Vec::new()).unwrap();
        submit_ms.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        let frame = loop {
            if let Some(f) = runtime.latest_frame() {
                break f;
            }
            std::thread::sleep(Duration::from_micros(200));
        };
        publish_ms.push(t1.elapsed().as_secs_f64() * 1000.0);
        published += 1;

        if frame.validate().is_err() {
            finite_ok = false;
        }
        if runtime.take_error().is_some() {
            finite_ok = false;
        }
    }
    let elapsed = start.elapsed().as_secs_f64();

    let mut submit_sorted = submit_ms.clone();
    submit_sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut publish_sorted = publish_ms.clone();
    publish_sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let heatmap = runtime.heatmap(0.0).expect("热力图应生成");
    let sleeping0 = runtime.sleeping(0).ok().flatten();
    let sleeping1 = runtime.sleeping(1).ok().flatten();

    runtime.shutdown();

    let report = format!(
        "{{\"ticks\":{ticks},\"published\":{published},\"finite_ok\":{finite_ok},\
         \"elapsed_sec\":{elapsed:.4},\"submit_ms_p50\":{sp50:.4},\"submit_ms_p95\":{sp95:.4},\
         \"submit_ms_max\":{smax:.4},\"publish_ms_p50\":{pp50:.4},\"publish_ms_p95\":{pp95:.4},\
         \"publish_ms_max\":{pmax:.4},\"heatmap_layers\":{hl},\"max_speed\":{ms:.6},\
         \"sleeping\":[{s0},{s1}],\"solver\":\"MockSolver\",\"native\":false}}",
        ticks = ticks,
        published = published,
        finite_ok = finite_ok,
        elapsed = elapsed,
        sp50 = percentile(&submit_sorted, 0.50),
        sp95 = percentile(&submit_sorted, 0.95),
        smax = submit_sorted.last().copied().unwrap_or(0.0),
        pp50 = percentile(&publish_sorted, 0.50),
        pp95 = percentile(&publish_sorted, 0.95),
        pmax = publish_sorted.last().copied().unwrap_or(0.0),
        hl = heatmap.layers.len(),
        ms = heatmap.max_speed,
        s0 = sleeping0.map(|v| v as u8).unwrap_or(2),
        s1 = sleeping1.map(|v| v as u8).unwrap_or(2),
    );
    println!("{report}");
}
