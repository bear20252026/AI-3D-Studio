#![allow(
    clippy::missing_transmute_annotations,
    clippy::redundant_pattern_matching
)]
//! Phase 3 · 原生 ThreadFit FFI（`studio-physics`）。
//!
//! 职责边界：
//!
//! - **FFI 绑定**：按上游 `ThreadFit.h` 声明 C ABI，运行时加载原生共享库。
//! - **单线程归属**：每个实例持有一个专用物理线程，句柄只在该线程内访问，
//!   与上游“一个句柄一个所有者线程”的约束一致。
//! - **三缓冲交接**：解算结果写入三缓冲环并发布；渲染/调用方无锁读取最新帧，
//!   读取路径不与物理线程争用互斥量。
//! - **显式失败**：原生库缺失、资产非法、参数越界或结果含 NaN/Inf 时返回
//!   `PhysicsError`，不回填占位几何或假数据。
//! - **可选 CPU sleep**：封装上游 0.4.0-rc.6 的逐片 `fit_local_sleep` /
//!   `fit_sleeping`；默认关闭，按稳定 tick 数启用。
//!
//! 边界说明：本 crate 不实现布料/骨骼算法本身；算法来自 vendored ThreadFit
//! 上游源码（MIT）。无可用原生库时，`PhysicsRuntime::open` 显式报错，
//! 离线推演只能经由测试专用的 `MockSolver` 进行。

pub mod config;
pub mod diagnostics;
pub mod error;
pub mod ffi;
pub mod heatmap;
pub mod native;
pub mod ring;
pub mod scheduler;

/// 离线模拟求解器：仅供测试与 soak 推演，不冒充原生 ThreadFit。
pub mod mock;

pub use config::{PhysicsConfig, StepCommand, StepInput};
pub use diagnostics::{FrameSample, RunAccumulator};
pub use error::PhysicsError;
pub use ffi::{FitCapsule, FitPlane, FitPoint, FitWind};
pub use heatmap::{HeatmapCell, HeatmapReport, LayerHeatmap};
pub use mock::MockSolver;
pub use native::{NativeStatus, Solver, SolverPath};
pub use ring::{LayerFrame, TripleRing, VertexFrame};
pub use scheduler::PhysicsRuntime;

/// 上游固定物理帧率（Hz）。
pub const DEFAULT_STEPS_PER_SECOND: f32 = 60.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mock::MockSolver;
    use std::time::Duration;

    fn sample_frame(seq: u64, layers: usize, count: usize) -> VertexFrame {
        let xyz: Vec<FitPoint> = (0..count)
            .map(|i| FitPoint::new(i as f32 * 0.01, 0.0, 0.0))
            .collect();
        let motion: Vec<FitPoint> = (0..count)
            .map(|i| FitPoint::new(0.0, i as f32 * 0.002, 0.0))
            .collect();
        VertexFrame {
            seq,
            layers: (0..layers)
                .map(|layer| LayerFrame {
                    layer: layer as i32,
                    count,
                    xyz: xyz.clone(),
                    motion: motion.clone(),
                    stats: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn ring_publishes_latest_frame_with_monotonic_seq() {
        let ring = TripleRing::new();
        assert!(ring.latest().is_none());

        for seq in 1..=5u64 {
            ring.publish(sample_frame(seq, 2, 4));
        }
        let latest = ring.latest().expect("应有已发布帧");
        assert_eq!(latest.seq, 5);
        assert_eq!(ring.latest_seq(), 5);
        assert_eq!(latest.layers.len(), 2);
        assert_eq!(latest.layers[0].count, 4);
    }

    #[test]
    fn ring_rejects_non_finite_frame() {
        let mut bad = sample_frame(1, 1, 3);
        bad.layers[0].xyz[1] = FitPoint::new(f32::NAN, 0.0, 0.0);
        assert!(bad.validate().is_err());

        let mut inf = sample_frame(2, 1, 3);
        inf.layers[0].motion[0] = FitPoint::new(f32::INFINITY, 0.0, 0.0);
        assert!(inf.validate().is_err());
    }

    #[test]
    fn heatmap_normalizes_speed_to_unit_range() {
        let frame = sample_frame(1, 1, 4);
        let report = HeatmapReport::from_frame(&frame, 0.0).expect("热力图应生成");
        assert_eq!(report.layers.len(), 1);
        let layer = &report.layers[0];
        assert!(layer.max_speed > 0.0);
        for cell in &layer.cells {
            assert!(cell.normalized >= 0.0 && cell.normalized <= 1.0);
        }
        // 最大速度单元归一化应为 1。
        let top = layer.cells.iter().fold(&layer.cells[0], |a, b| {
            if b.normalized > a.normalized {
                b
            } else {
                a
            }
        });
        assert!((top.normalized - 1.0).abs() < 1e-6);
    }

    #[test]
    fn scheduler_roundtrip_publishes_frames_and_reports_sleep() {
        let solver = MockSolver::new(2, 6, vec![Some(false), Some(true)]);
        let mut runtime = PhysicsRuntime::with_solver(
            Box::new(solver),
            NativeStatus::Unavailable {
                reason: "测试模拟实例".to_string(),
            },
            2,
        );

        runtime.step(StepCommand::default(), Vec::new()).unwrap();
        runtime
            .set_pose(0, vec![FitPoint::default(); 6], Vec::new())
            .unwrap();
        runtime.set_local_sleep(8).unwrap();

        // 等待物理线程发布帧。
        let frame = loop {
            if let Some(f) = runtime.latest_frame() {
                break f;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(frame.layers.len(), 2);
        assert!(runtime.take_error().is_none());

        assert_eq!(runtime.sleeping(0).unwrap(), Some(false));
        assert_eq!(runtime.sleeping(1).unwrap(), Some(true));
        assert!(runtime.heatmap(1.0).is_ok());

        runtime.shutdown();
    }

    #[test]
    fn scheduler_records_solver_error_without_fake_frame() {
        let mut solver = MockSolver::new(1, 3, Vec::new());
        solver.fail_step = true;
        let mut runtime = PhysicsRuntime::with_solver(
            Box::new(solver),
            NativeStatus::Unavailable {
                reason: "测试模拟实例".to_string(),
            },
            1,
        );
        runtime.step(StepCommand::default(), Vec::new()).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert!(runtime.take_error().is_some());
        // 失败步骤不得发布假帧。
        assert!(runtime.latest_frame().is_none());
        runtime.shutdown();
    }

    #[test]
    fn native_library_loads_when_built() {
        use crate::native::NativeLibrary;
        match NativeLibrary::load() {
            Ok(lib) => println!("原生库已加载：{}", lib.located.display()),
            Err(e) => {
                if option_env!("TF_NATIVE_BUILD") == Some("built") {
                    panic!("原生库已构建但运行时加载失败：{e}");
                }
                println!("原生库不可用（符合预期）：{e}");
            }
        }
    }

    #[test]
    fn diagnostics_accumulates_frames_energy_and_bounds() {
        use crate::diagnostics::RunAccumulator;
        let mut frame = sample_frame(1, 1, 2);
        frame.layers[0].motion = vec![FitPoint::new(3.0, 0.0, 0.0), FitPoint::new(0.0, 4.0, 0.0)];
        let mut acc = RunAccumulator::new();
        let s = acc.observe(&frame);
        assert_eq!(s.vertices, 2);
        assert_eq!(s.non_finite, 0);
        // 0.5 * (3² + 4²) = 12.5
        assert!((s.kinetic_energy - 12.5).abs() < 1e-6);
        assert!((s.max_speed - 4.0).abs() < 1e-6);
        assert_eq!(acc.frames(), 1);
        assert_eq!(acc.finite_frames(), 1);
        assert!((acc.energy_peak() - 12.5).abs() < 1e-6);

        let bad = sample_frame(2, 1, 2);
        let mut bad_mut = bad;
        bad_mut.layers[0].xyz[0] = FitPoint::new(f32::NAN, 0.0, 0.0);
        acc.observe(&bad_mut);
        assert_eq!(acc.non_finite_total(), 1);
        assert_eq!(acc.finite_frames(), 1);
    }

    #[test]
    fn heatmap_reads_upstream_contact_stats() {
        use crate::config::stats_index;
        let mut frame = sample_frame(1, 1, 2);
        let mut stats = vec![0.0f32; 32];
        stats[stats_index::CONTACT_EVENTS] = 5.0;
        stats[stats_index::CONTACT_DEPTH] = 0.02;
        stats[stats_index::SELF_EVENTS] = 2.0;
        stats[stats_index::SELF_DEPTH] = 0.01;
        frame.layers[0].stats = stats;
        let report = HeatmapReport::from_frame(&frame, 0.0).expect("热力图应生成");
        assert_eq!(report.contact_events, 5);
        assert_eq!(report.self_events, 2);
        assert!((report.contact_depth - 0.02).abs() < 1e-6);
        assert!((report.self_depth - 0.01).abs() < 1e-6);
    }

    #[test]
    fn open_rejects_empty_profile_without_panic() {
        let config = PhysicsConfig::default();
        let result = PhysicsRuntime::open(&[], &config);
        // 原生库可用时应报 InvalidProfile；不可用时报 NativeUnavailable。
        assert!(result.is_err());
        match result.err().unwrap() {
            PhysicsError::InvalidProfile(_) | PhysicsError::NativeUnavailable(_) => {}
            other => panic!("意外错误类型：{other:?}"),
        }
    }
}
