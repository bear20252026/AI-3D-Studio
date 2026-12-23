//! 专用物理线程与三缓冲交接调度。
//!
//! 每个 `PhysicsRuntime` 拥有一个专用物理线程，求解器句柄只在该线程内访问；
//! 调用方通过命令通道提交姿态/步进/sleep 指令，结果由三缓冲环发布，读取路径
//! 不持有互斥锁、不与物理线程争用。

use crate::config::StepCommand;
use crate::error::PhysicsError;
use crate::ffi::{FitPlane, FitPoint, FitWind};
use crate::heatmap::HeatmapReport;
use crate::native::{NativeLibrary, NativeStatus, Solver, SolverPath};
use crate::ring::{TripleRing, VertexFrame};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{Builder, JoinHandle};

enum Command {
    Step {
        cmd: StepCommand,
        winds: Vec<FitWind>,
    },
    Pose {
        layer: i32,
        points: Vec<FitPoint>,
        planes: Vec<FitPlane>,
    },
    LocalSleep(i32),
    Reset,
    Discontinuity,
    Sleeping {
        layer: i32,
        reply: SyncSender<Result<Option<bool>, PhysicsError>>,
    },
    Shutdown,
}

/// 运行时句柄：调用方持有的唯一入口。
pub struct PhysicsRuntime {
    sender: SyncSender<Command>,
    ring: Arc<TripleRing>,
    worker: Option<JoinHandle<()>>,
    status: NativeStatus,
    path: SolverPath,
    last_error: Arc<Mutex<Option<PhysicsError>>>,
    parts: usize,
    /// 保持原生库已加载；句柄函数指针在库卸载后失效。
    _library: Option<NativeLibrary>,
}

impl PhysicsRuntime {
    /// 加载原生库并按资产字节打开实例；原生库不可用或资产非法时显式返回错误。
    pub fn open(
        profile: &[u8],
        config: &crate::config::PhysicsConfig,
    ) -> Result<Self, PhysicsError> {
        let library = NativeLibrary::load()?;
        let status = NativeStatus::Available {
            dir: library
                .located
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            library: library
                .located
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
        };
        let instance = library.open_instance(profile, config)?;
        let parts = instance.parts();
        let path = status.to_path();
        let mut runtime = Self::with_solver_and_path(Box::new(instance), status, path, parts);
        runtime._library = Some(library);
        Ok(runtime)
    }

    /// 注入求解器抽象（测试/离线推演用）。`status` 如实标注原生库状态。
    pub fn with_solver(solver: Box<dyn Solver + Send>, status: NativeStatus, parts: usize) -> Self {
        let path = status.to_path();
        Self::with_solver_and_path(solver, status, path, parts)
    }

    /// 注入求解器并显式标注求解路径（离线 mock 推演使用）。
    pub fn with_solver_and_path(
        solver: Box<dyn Solver + Send>,
        status: NativeStatus,
        path: SolverPath,
        parts: usize,
    ) -> Self {
        let (sender, rx): (SyncSender<Command>, Receiver<Command>) = sync_channel(16);
        let ring = Arc::new(TripleRing::new());
        let ring_worker = ring.clone();
        let last_error = Arc::new(Mutex::new(None));
        last_error.lock().unwrap().take();
        let last_error_worker = last_error.clone();

        let worker = Builder::new()
            .name("studio-physics".to_string())
            .spawn(move || {
                let mut solver = solver;
                while let Ok(cmd) = rx.recv() {
                    let outcome = match cmd {
                        Command::Step { cmd, winds } => solver.step(&cmd, &winds),
                        Command::Pose {
                            layer,
                            points,
                            planes,
                        } => solver.set_pose(layer, points, planes),
                        Command::LocalSleep(quiet) => solver.set_local_sleep(quiet),
                        Command::Reset => solver.reset(),
                        Command::Discontinuity => solver.discontinuity(),
                        Command::Sleeping { layer, reply } => {
                            let _ = reply.send(solver.sleeping(layer));
                            continue;
                        }
                        Command::Shutdown => break,
                    };

                    if let Err(e) = outcome {
                        *last_error_worker.lock().unwrap() = Some(e);
                        continue;
                    }

                    match solver.read_frame() {
                        Ok(layers) => {
                            ring_worker.publish(VertexFrame { seq: 0, layers });
                        }
                        Err(e) => *last_error_worker.lock().unwrap() = Some(e),
                    }
                }
            })
            .expect("物理线程启动失败");

        Self {
            sender,
            ring,
            worker: Some(worker),
            status,
            path,
            last_error,
            parts,
            _library: None,
        }
    }

    /// 原生库状态（可用 / 不可用及原因）。
    pub fn native_status(&self) -> &NativeStatus {
        &self.status
    }

    /// 本轮实际求解路径（真实 FFI / 离线 mock / 不可用）。
    pub fn solver_path(&self) -> &SolverPath {
        &self.path
    }

    /// 层数。
    pub fn parts(&self) -> usize {
        self.parts
    }

    /// 取走上一次物理线程记录的错误（不主动清除后续错误）。
    pub fn take_error(&self) -> Option<PhysicsError> {
        self.last_error.lock().unwrap().take()
    }

    /// 提交一步解算输入。
    pub fn step(&self, cmd: StepCommand, winds: Vec<FitWind>) -> Result<(), PhysicsError> {
        self.sender
            .send(Command::Step { cmd, winds })
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))
    }

    /// 提交某层姿态与可选支撑面。
    pub fn set_pose(
        &self,
        layer: i32,
        points: Vec<FitPoint>,
        planes: Vec<FitPlane>,
    ) -> Result<(), PhysicsError> {
        self.sender
            .send(Command::Pose {
                layer,
                points,
                planes,
            })
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))
    }

    /// 开关/配置逐片 CPU sleep（0 关闭，2..=36000 稳定 tick 数）。
    pub fn set_local_sleep(&self, quiet: i32) -> Result<(), PhysicsError> {
        self.sender
            .send(Command::LocalSleep(quiet))
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))
    }

    pub fn reset(&self) -> Result<(), PhysicsError> {
        self.sender
            .send(Command::Reset)
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))
    }

    pub fn discontinuity(&self) -> Result<(), PhysicsError> {
        self.sender
            .send(Command::Discontinuity)
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))
    }

    /// 查询某层是否处于 sleep 跳过状态（诊断用）。
    pub fn sleeping(&self, layer: i32) -> Result<Option<bool>, PhysicsError> {
        let (reply, rx) = sync_channel(1);
        self.sender
            .send(Command::Sleeping { layer, reply })
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))?;
        rx.recv()
            .map_err(|e| PhysicsError::ChannelClosed(e.to_string()))?
    }

    /// 读取最新已发布帧（拷贝，无锁）。
    pub fn latest_frame(&self) -> Option<VertexFrame> {
        self.ring.latest()
    }

    /// 基于最新帧生成速度热力图。
    pub fn heatmap(&self, reference_speed: f32) -> Result<HeatmapReport, PhysicsError> {
        let frame = self
            .ring
            .latest()
            .ok_or_else(|| PhysicsError::ChannelClosed("尚无已发布帧".to_string()))?;
        HeatmapReport::from_frame(&frame, reference_speed)
    }

    /// 停止物理线程并回收句柄。
    pub fn shutdown(&mut self) {
        if let Ok(_) = self.sender.send(Command::Shutdown) {
            if let Some(w) = self.worker.take() {
                let _ = w.join();
            }
        }
    }
}

impl Drop for PhysicsRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}
