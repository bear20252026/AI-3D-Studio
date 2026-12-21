//! # M1-03 本机资源：检查、条款确认与缓存复用
//!
//! 本模块供 M1-05 宿主接线、M1-08 观察窗口展示状态。职责边界：
//!
//! - **检查（只读）**：核对随附资源、Companion 本机转换结果的大小 / SHA-256 /
//!   兼容版本，区分必需与可选；输出协议 `consent_required` / `missing_assets`
//!   所需结构。检查阶段不下载、不挂载、不展示预览、不应用预设。
//! - **确认记录**：按用户、资源 ID、版本、条款摘要、选择与时间记录到本机状态文件；
//!   条款摘要变化后旧记录失效。无头 / 非交互调用不能代替用户接受条款。
//! - **准备 / 补齐**：仅在有效确认后，通过可注入的 [`Provisioner`] 互补必要依赖；
//!   single-flight 合并并发请求，有效缓存不重下不重转，原子 staging + 校验通过后
//!   替换，失败保留旧版本。
//!
//! 协议类型复用 `studio-protocol`；本模块不引入浏览器、进程对象或网络客户端。

pub mod check;
pub mod config;
pub mod consent;
pub mod digest;
pub mod error;
pub mod interact;
pub mod manifest;
pub mod provision;
pub mod report;
pub mod time;

pub use check::{
    check, AssetStatus, AssetState, CheckOutcome, CheckReport, CheckTotals, ConsentStatus,
};
pub use config::AssetConfig;
pub use consent::{
    catalog, ConsentDecision, ConsentRecord, ConsentSpec, ConsentStore, RecordState,
    spec_by_id,
};
pub use error::{AssetError, ProvisionError};
pub use interact::{run_interactive_console, InteractOutcome};
pub use manifest::{EpicSources, Manifest, ManifestEntry};
pub use provision::{
    prepare, ensure, DefaultProvisioner, PrepareReport, ProvisionContext, Provisioner,
    SingleFlight,
};
pub use report::{build_status, FirstRunStatus, ResourceView, status_view};
