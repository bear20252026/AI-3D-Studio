//! 上游 ThreadFit C ABI 绑定（对应 `vendor/ThreadFit/ThreadFit/runtime/src/ThreadFit.h`）。
//!
//! 坐标单位：米、秒、千克，右手系 Z 向上。每个句柄归属单一所有者线程。
//! 返回的指针归句柄所有，调用方不得释放；需要留档必须拷贝。
//!
//! 本模块只做 ABI 声明与符号解析，不含任何物理算法；安全语义在 `native` / `scheduler` 层。

use std::ffi::c_void;
use std::os::raw::{c_char, c_int};

/// 不透明 Garment 句柄。
pub type FitHandle = *mut c_void;
/// 不透明 Draw 句柄（Phase 3 暂未使用渲染适配器，仅保留类型）。
pub type FitDrawHandle = *mut c_void;

/// 三维点（米），与上游 `FitPoint` 布局一致。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitPoint {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl FitPoint {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }

    pub fn magnitude(&self) -> f32 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

/// 局部支撑面：单位外法线 + 允许内移余量（米）。零法线停用。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitPlane {
    pub normal: FitPoint,
    pub gap: f32,
}

/// 移动胶囊碰撞体：端点 a/b + 半径 ra/rb。球体两端点相同即可。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitCapsule {
    pub a: FitPoint,
    pub ra: f32,
    pub b: FitPoint,
    pub rb: f32,
}

/// 风源：世界速度 + 局部跟随梯度 + bias；梯度 0、bias 1 覆盖整件衣服。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FitWind {
    pub velocity: FitPoint,
    pub gradient: FitPoint,
    pub bias: f32,
}

// ---- 函数指针类型（与 ThreadFit.h 签名一致） ----

pub type FnOpen = unsafe extern "C" fn(
    bytes: *const c_void,
    size: usize,
    substeps: c_int,
    override_passes: c_int,
    steps_per_second: f32,
) -> FitHandle;

pub type FnParts = unsafe extern "C" fn(handle: FitHandle) -> c_int;
pub type FnLocalSleep = unsafe extern "C" fn(handle: FitHandle, quiet_steps: c_int) -> c_int;
pub type FnSleeping = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> c_int;
pub type FnNodes = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> c_int;
pub type FnCount = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> c_int;
pub type FnClose = unsafe extern "C" fn(handle: FitHandle);
pub type FnReset = unsafe extern "C" fn(handle: FitHandle);
pub type FnStep = unsafe extern "C" fn(
    handle: FitHandle,
    input: *const f32,
    capsules: *const FitCapsule,
    count: c_int,
) -> c_int;
pub type FnStepWinds = unsafe extern "C" fn(
    handle: FitHandle,
    input: *const f32,
    capsules: *const FitCapsule,
    count: c_int,
    winds: *const FitWind,
    n: c_int,
) -> c_int;
pub type FnPose = unsafe extern "C" fn(
    handle: FitHandle,
    layer: c_int,
    posed: *const FitPoint,
    count: c_int,
    planes: *const FitPlane,
) -> c_int;
pub type FnXyz = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> *const FitPoint;
pub type FnMotion = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> *const FitPoint;
pub type FnStats = unsafe extern "C" fn(handle: FitHandle, layer: c_int) -> *const f32;
pub type FnSetRootVelocity =
    unsafe extern "C" fn(handle: FitHandle, x: f32, y: f32, z: f32) -> c_int;
pub type FnInertia = unsafe extern "C" fn(handle: FitHandle, translation: f32, rotation: f32) -> c_int;
pub type FnDiscontinuity = unsafe extern "C" fn(handle: FitHandle);
pub type FnReferenceBody =
    unsafe extern "C" fn(handle: FitHandle, cloud: *const FitPoint, count: c_int) -> c_int;
pub type FnReferenceMeasure = unsafe extern "C" fn(
    handle: FitHandle,
    layer: c_int,
    out: *const f32,
    count: c_int,
) -> c_int;
pub type FnSetIncidence = unsafe extern "C" fn(handle: FitHandle, mix: f32) -> c_int;

/// 已解析的原生符号集合。生命周期与 `libloading::Library` 绑定；
/// 符号均为函数指针，可按值拷贝。
#[derive(Clone, Copy)]
pub struct Symbols {
    pub fit_open: FnOpen,
    pub fit_parts: FnParts,
    pub fit_local_sleep: FnLocalSleep,
    pub fit_sleeping: FnSleeping,
    pub fit_nodes: FnNodes,
    pub fit_count: FnCount,
    pub fit_close: FnClose,
    pub fit_reset: FnReset,
    pub fit_step: FnStep,
    pub fit_step_winds: FnStepWinds,
    pub fit_pose: FnPose,
    pub fit_xyz: FnXyz,
    pub fit_motion: FnMotion,
    pub fit_stats: FnStats,
    pub fit_set_root_velocity: FnSetRootVelocity,
    pub fit_inertia: FnInertia,
    pub fit_discontinuity: FnDiscontinuity,
    pub fit_reference_body: FnReferenceBody,
    pub fit_reference_measure: FnReferenceMeasure,
    pub fit_set_incidence: FnSetIncidence,
}

/// 符号名清单，便于在 `libloading` 中按名取址。
pub const SYMBOL_NAMES: &[&str] = &[
    "fit_open",
    "fit_parts",
    "fit_local_sleep",
    "fit_sleeping",
    "fit_nodes",
    "fit_count",
    "fit_close",
    "fit_reset",
    "fit_step",
    "fit_step_winds",
    "fit_pose",
    "fit_xyz",
    "fit_motion",
    "fit_stats",
    "fit_set_root_velocity",
    "fit_inertia",
    "fit_discontinuity",
    "fit_reference_body",
    "fit_reference_measure",
    "fit_set_incidence",
];

impl Symbols {
    /// 从已加载的原生库解析全部符号；任一缺失即返回错误（不静默降级）。
    ///
    /// # Safety
    /// `lib` 必须是已成功打开的原生库，且在返回的 `Symbols` 使用期间保持存活。
    pub unsafe fn load(lib: &libloading::Library) -> Result<Self, String> {
        unsafe {
            let sym = |name: &str| -> Result<*const c_void, String> {
                lib.get::<*const c_void>(name.as_bytes())
                    .map(|p| *p)
                    .map_err(|e| format!("符号 {name} 解析失败：{e}"))
            };
            Ok(Symbols {
                fit_open: std::mem::transmute(sym("fit_open")?),
                fit_parts: std::mem::transmute(sym("fit_parts")?),
                fit_local_sleep: std::mem::transmute(sym("fit_local_sleep")?),
                fit_sleeping: std::mem::transmute(sym("fit_sleeping")?),
                fit_nodes: std::mem::transmute(sym("fit_nodes")?),
                fit_count: std::mem::transmute(sym("fit_count")?),
                fit_close: std::mem::transmute(sym("fit_close")?),
                fit_reset: std::mem::transmute(sym("fit_reset")?),
                fit_step: std::mem::transmute(sym("fit_step")?),
                fit_step_winds: std::mem::transmute(sym("fit_step_winds")?),
                fit_pose: std::mem::transmute(sym("fit_pose")?),
                fit_xyz: std::mem::transmute(sym("fit_xyz")?),
                fit_motion: std::mem::transmute(sym("fit_motion")?),
                fit_stats: std::mem::transmute(sym("fit_stats")?),
                fit_set_root_velocity: std::mem::transmute(sym("fit_set_root_velocity")?),
                fit_inertia: std::mem::transmute(sym("fit_inertia")?),
                fit_discontinuity: std::mem::transmute(sym("fit_discontinuity")?),
                fit_reference_body: std::mem::transmute(sym("fit_reference_body")?),
                fit_reference_measure: std::mem::transmute(sym("fit_reference_measure")?),
                fit_set_incidence: std::mem::transmute(sym("fit_set_incidence")?),
            })
        }
    }
}

// 避免未使用告警（c_char / FitDrawHandle 保留给后续渲染适配器阶段）。
#[allow(dead_code)]
type _Unused = (*const c_char, FitDrawHandle);
