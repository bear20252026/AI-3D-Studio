//! 原生 ThreadFit 库加载与句柄封装。
//!
//! `NativeLibrary` 负责 dlopen/LoadLibrary 与符号解析；`NativeInstance` 持有
//! 一个上游 `Fit*` 句柄，所有 FFI 调用都在物理线程内发生。

use crate::config::{PhysicsConfig, StepCommand};
use crate::error::PhysicsError;
use crate::ffi::{FitCapsule, FitHandle, FitPlane, FitPoint, FitWind, Symbols};
use crate::ring::LayerFrame;
use std::os::raw::c_int;
use std::path::PathBuf;

/// 上游 `Stats` 数组长度（`Flow.cpp` 中 `float a[32]`）。
pub const STATS_LEN: usize = 32;

/// 原生库状态。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeStatus {
    /// 库已构建并可被运行时定位。
    Available { dir: String, library: String },
    /// 库不可用（子模块缺失、平台未构建或动态链接失败）。
    Unavailable { reason: String },
}

/// 运行时实际求解路径标识。
///
/// 用于在报告/JSON 中如实写明本轮跑的是哪条路径：
/// `NativeThreadFit` 为真实上游 C++ 求解器经 FFI 步进；
/// `FallbackMock` 为测试/离线推演注入的离线模拟（不冒充 ThreadFit）；
/// `NativeUnavailable` 为原生库不可用，未加载任何求解器。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SolverPath {
    /// 真实 ThreadFit 原生库（记录已加载的库文件名）。
    NativeThreadFit { library: String },
    /// 离线模拟求解器（仅测试/推演路径，不冒充上游）。
    FallbackMock { reason: String },
    /// 原生库不可用，未进入求解路径。
    NativeUnavailable { reason: String },
}

impl SolverPath {
    /// 机器可读路径标签，用于 JSON 输出。
    pub fn label(&self) -> &'static str {
        match self {
            SolverPath::NativeThreadFit { .. } => "native_threadfit",
            SolverPath::FallbackMock { .. } => "fallback_mock",
            SolverPath::NativeUnavailable { .. } => "native_unavailable",
        }
    }

    /// 是否为真实 ThreadFit FFI 路径。
    pub fn is_native(&self) -> bool {
        matches!(self, SolverPath::NativeThreadFit { .. })
    }

    /// 人类可读描述（含原因/库名）。
    pub fn describe(&self) -> String {
        match self {
            SolverPath::NativeThreadFit { library } => {
                format!("真实 ThreadFit FFI：已加载原生库 {library}")
            }
            SolverPath::FallbackMock { reason } => {
                format!("离线模拟 fallback（未加载原生库）：{reason}")
            }
            SolverPath::NativeUnavailable { reason } => {
                format!("原生库不可用：{reason}")
            }
        }
    }
}

impl NativeStatus {
    /// 由状态派生求解路径标签。
    pub fn to_path(&self) -> SolverPath {
        match self {
            NativeStatus::Available { library, .. } => SolverPath::NativeThreadFit {
                library: library.clone(),
            },
            NativeStatus::Unavailable { reason } => SolverPath::NativeUnavailable {
                reason: reason.clone(),
            },
        }
    }
}

fn candidate_library_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "threadfit_native.dll"
    } else if cfg!(target_os = "macos") {
        "libthreadfit_native.dylib"
    } else {
        "libthreadfit_native.so"
    }
}

/// 已加载的原生库（符号解析成功后才视为可用）。
pub struct NativeLibrary {
    _lib: libloading::Library,
    pub symbols: Symbols,
    pub located: PathBuf,
}

impl NativeLibrary {
    /// 按 build.rs 输出目录 → 可执行文件旁 → 系统默认路径顺序尝试加载。
    pub fn load() -> Result<Self, PhysicsError> {
        let name = candidate_library_name();
        let mut candidates: Vec<PathBuf> = Vec::new();

        if let Some(dir) = option_env!("TF_NATIVE_DIR") {
            if !dir.is_empty() {
                candidates.push(PathBuf::from(dir).join(name));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(name));
            }
        }
        candidates.push(PathBuf::from(name));

        let mut last: Option<PhysicsError> = None;
        for path in candidates {
            match unsafe { libloading::Library::new(&path) } {
                Ok(lib) => {
                    // 先解析符号；任一缺失即按不可用处理，不保留半初始化库。
                    let symbols =
                        unsafe { Symbols::load(&lib) }.map_err(PhysicsError::NativeUnavailable)?;
                    return Ok(Self {
                        _lib: lib,
                        symbols,
                        located: path,
                    });
                }
                Err(e) => {
                    last = Some(PhysicsError::NativeUnavailable(format!(
                        "{}：{e}",
                        path.display()
                    )));
                }
            }
        }
        Err(last.unwrap_or_else(|| {
            PhysicsError::NativeUnavailable("没有可用的原生库候选路径".to_string())
        }))
    }

    /// 打开一个物理实例。`profile` 为上游 `compile_outfit` 产出的物理资产字节。
    pub fn open_instance(
        &self,
        profile: &[u8],
        config: &PhysicsConfig,
    ) -> Result<NativeInstance, PhysicsError> {
        if profile.is_empty() {
            return Err(PhysicsError::InvalidProfile("资产字节为空".to_string()));
        }
        let h = unsafe {
            (self.symbols.fit_open)(
                profile.as_ptr() as *const _,
                profile.len(),
                config.substeps,
                config.override_passes,
                config.steps_per_second.round() as c_int,
            )
        };
        if h.is_null() {
            return Err(PhysicsError::InvalidProfile(
                "fit_open 返回空句柄：资产非法或与当前库版本不匹配".to_string(),
            ));
        }

        let parts = unsafe { (self.symbols.fit_parts)(h) };
        if parts < 0 {
            unsafe { (self.symbols.fit_close)(h) };
            return Err(PhysicsError::InvalidArgument(format!(
                "fit_parts 返回 {parts}"
            )));
        }

        let mut counts = Vec::with_capacity(parts as usize);
        for layer in 0..parts {
            let n = unsafe { (self.symbols.fit_count)(h, layer) };
            if n < 0 {
                unsafe { (self.symbols.fit_close)(h) };
                return Err(PhysicsError::InvalidArgument(format!(
                    "层 {layer} fit_count 返回 {n}"
                )));
            }
            counts.push(n as usize);
        }

        unsafe {
            (self.symbols.fit_inertia)(h, config.inertia_translation, config.inertia_rotation);
            (self.symbols.fit_set_root_velocity)(
                h,
                config.root_velocity[0],
                config.root_velocity[1],
                config.root_velocity[2],
            );
        }

        let mut instance = NativeInstance {
            symbols: self.symbols,
            handle: h,
            parts: parts as usize,
            counts,
            closed: false,
        };
        if config.sleep_quiet_steps > 0 {
            instance.set_local_sleep(config.sleep_quiet_steps)?;
        }
        Ok(instance)
    }
}

/// 上游 `Fit*` 句柄的安全封装。句柄仅在物理线程内独占访问。
pub struct NativeInstance {
    symbols: Symbols,
    handle: FitHandle,
    parts: usize,
    counts: Vec<usize>,
    closed: bool,
}

// 安全：句柄在构造后只由专用物理线程访问，不跨线程共享；NativeInstance 整体
// 移入工作线程，符合上游“一个句柄一个所有者线程”的约定。
unsafe impl Send for NativeInstance {}

/// 求解器抽象：便于调度层注入模拟实例做无原生库的测试与离线推演。
pub trait Solver: Send {
    fn parts(&self) -> usize;
    fn step(&mut self, cmd: &StepCommand, winds: &[FitWind]) -> Result<(), PhysicsError>;
    fn set_pose(
        &mut self,
        layer: i32,
        points: Vec<FitPoint>,
        planes: Vec<FitPlane>,
    ) -> Result<(), PhysicsError>;
    fn set_local_sleep(&mut self, quiet: i32) -> Result<(), PhysicsError>;
    fn sleeping(&self, layer: i32) -> Result<Option<bool>, PhysicsError>;
    fn reset(&mut self) -> Result<(), PhysicsError>;
    fn discontinuity(&mut self) -> Result<(), PhysicsError>;
    fn read_frame(&self) -> Result<Vec<LayerFrame>, PhysicsError>;
}

impl Drop for NativeInstance {
    fn drop(&mut self) {
        if !self.closed && !self.handle.is_null() {
            unsafe { (self.symbols.fit_close)(self.handle) };
            self.closed = true;
        }
    }
}

impl NativeInstance {
    fn require_open(&self) -> Result<(), PhysicsError> {
        if self.closed {
            Err(PhysicsError::AlreadyClosed)
        } else {
            Ok(())
        }
    }

    fn layer_bounds(&self, layer: i32) -> Result<usize, PhysicsError> {
        if layer < 0 || layer as usize >= self.parts {
            return Err(PhysicsError::InvalidArgument(format!(
                "层号 {layer} 越界（共 {} 层）",
                self.parts
            )));
        }
        Ok(layer as usize)
    }
}

impl Solver for NativeInstance {
    fn parts(&self) -> usize {
        self.parts
    }

    fn step(&mut self, cmd: &StepCommand, winds: &[FitWind]) -> Result<(), PhysicsError> {
        self.require_open()?;
        let raw = cmd.input.into_raw();
        let rc = unsafe {
            if winds.is_empty() {
                (self.symbols.fit_step)(
                    self.handle,
                    raw.as_ptr(),
                    cmd.capsules.as_ptr(),
                    cmd.capsules.len() as i32,
                )
            } else {
                (self.symbols.fit_step_winds)(
                    self.handle,
                    raw.as_ptr(),
                    cmd.capsules.as_ptr(),
                    cmd.capsules.len() as i32,
                    winds.as_ptr(),
                    winds.len() as i32,
                )
            }
        };
        if rc != 0 {
            return Err(PhysicsError::InvalidArgument(format!("fit_step 返回 {rc}")));
        }
        Ok(())
    }

    fn set_pose(
        &mut self,
        layer: i32,
        points: Vec<FitPoint>,
        planes: Vec<FitPlane>,
    ) -> Result<(), PhysicsError> {
        self.require_open()?;
        let li = self.layer_bounds(layer)?;
        let expected = self.counts[li];
        if points.len() != expected {
            return Err(PhysicsError::InvalidArgument(format!(
                "层 {layer} 姿态点数 {} 与控制点数 {expected} 不一致",
                points.len()
            )));
        }
        if !planes.is_empty() && planes.len() != expected {
            return Err(PhysicsError::InvalidArgument(format!(
                "层 {layer} 支撑面数 {} 与控制点数 {expected} 不一致",
                planes.len()
            )));
        }
        let planes_ptr = if planes.is_empty() {
            std::ptr::null()
        } else {
            planes.as_ptr()
        };
        let rc = unsafe {
            (self.symbols.fit_pose)(
                self.handle,
                layer,
                points.as_ptr(),
                points.len() as i32,
                planes_ptr,
            )
        };
        if rc != 0 {
            return Err(PhysicsError::InvalidArgument(format!(
                "fit_pose(层 {layer}) 返回 {rc}"
            )));
        }
        Ok(())
    }

    fn set_local_sleep(&mut self, quiet: i32) -> Result<(), PhysicsError> {
        self.require_open()?;
        if quiet < 0 {
            return Err(PhysicsError::InvalidArgument(format!(
                "quiet_steps={quiet} 不能为负"
            )));
        }
        let rc = unsafe { (self.symbols.fit_local_sleep)(self.handle, quiet) };
        if rc != 0 {
            return Err(PhysicsError::InvalidArgument(format!(
                "fit_local_sleep 返回 {rc}"
            )));
        }
        Ok(())
    }

    fn sleeping(&self, layer: i32) -> Result<Option<bool>, PhysicsError> {
        self.require_open()?;
        self.layer_bounds(layer)?;
        let rc = unsafe { (self.symbols.fit_sleeping)(self.handle, layer) };
        match rc {
            1 => Ok(Some(true)),
            0 => Ok(Some(false)),
            _ => Ok(None), // -1：句柄/层无效
        }
    }

    fn reset(&mut self) -> Result<(), PhysicsError> {
        self.require_open()?;
        unsafe { (self.symbols.fit_reset)(self.handle) };
        Ok(())
    }

    fn discontinuity(&mut self) -> Result<(), PhysicsError> {
        self.require_open()?;
        unsafe { (self.symbols.fit_discontinuity)(self.handle) };
        Ok(())
    }

    fn read_frame(&self) -> Result<Vec<LayerFrame>, PhysicsError> {
        self.require_open()?;
        let mut out = Vec::with_capacity(self.parts);
        for layer in 0..self.parts as i32 {
            let count = self.counts[layer as usize];
            let xyz_ptr = unsafe { (self.symbols.fit_xyz)(self.handle, layer) };
            let motion_ptr = unsafe { (self.symbols.fit_motion)(self.handle, layer) };
            if xyz_ptr.is_null() || motion_ptr.is_null() {
                return Err(PhysicsError::FfiNull("fit_xyz/fit_motion"));
            }
            let xyz = unsafe { std::slice::from_raw_parts(xyz_ptr, count) }.to_vec();
            let motion = unsafe { std::slice::from_raw_parts(motion_ptr, count) }.to_vec();
            let stats_ptr = unsafe { (self.symbols.fit_stats)(self.handle, layer) };
            // 上游 `Stats` 为 32 浮点数组；空指针按零标量处理，不伪造事件计数。
            let stats = if stats_ptr.is_null() {
                Vec::new()
            } else {
                unsafe { std::slice::from_raw_parts(stats_ptr, STATS_LEN) }.to_vec()
            };
            let frame = LayerFrame {
                layer,
                count,
                xyz,
                motion,
                stats,
            };
            frame.validate()?;
            out.push(frame);
        }
        Ok(out)
    }
}

/// 保留类型引用，避免未使用告警。
#[allow(dead_code)]
fn _capsule_ref(_: &FitCapsule) {}
