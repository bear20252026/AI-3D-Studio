#![allow(clippy::result_large_err)]
//! # studio-protocol · 会话协议 v1
//!
//! AI-3D-Studio M1-01 交付：命令通道信封、稳定枚举、错误结构、状态快照、
//! 抓帧元数据、工作进程协议、订阅事件、校验与幂等指纹。
//!
//! 本包只包含纯数据类型与 Serde 序列化，**不依赖浏览器、进程对象或
//! 异步运行时**，可供 host（05）、CLI（06）、观察窗口（08）与后续
//! MCP / SDK 共同复用。字段表、单位、ID 语义、传输 framing、错误码表、
//! 版本兼容与幂等重试规则见仓库 `tests/contracts/PROTOCOL.md`。
//!
//! ## 快速一览
//!
//! 请求信封：
//!
//! ```json
//! {
//!   "protocol_version": 1,
//!   "request_id": "req-01J7EXAMPLE0001",
//!   "session_id": "demo",
//!   "method": "open",
//!   "params": { "project_path": "output/Lilia-Contact.humanoit" }
//! }
//! ```
//!
//! 响应信封：
//!
//! ```json
//! {
//!   "protocol_version": 1,
//!   "request_id": "req-01J7EXAMPLE0001",
//!   "ok": true,
//!   "result": { "task_id": "task-1", "status": "queued" }
//! }
//! ```

pub mod capture;
pub mod enums;
pub mod envelope;
pub mod error;
pub mod fingerprint;
pub mod ids;
pub mod metrics;
pub mod payloads;
pub mod state;
pub mod subscription;
pub mod util;
pub mod validation;
pub mod version;
pub mod worker;

// —— 顶层常用类型重导出 ——

pub use capture::{CameraPoint, CameraSpec, CaptureImage, CaptureMetadata};
pub use enums::{ErrorCode, LoadPhase, Method, RenderBackend, TaskStatus, Topic};
pub use envelope::{RequestEnvelope, ResponseEnvelope};
pub use error::{AssetRequirement, ConsentRequirement, ErrorBody, ErrorDetails};
pub use fingerprint::{classify, fingerprint, ReplayDecision};
pub use ids::{Generation, ProjectVersion, RequestId, SessionId, TargetObjectId, TaskId};
pub use metrics::{
    CacheMetrics, FrameMetrics, MetricsParams, MetricsSnapshot, ProcessMetrics, QueueMetrics,
    RecoveryMetrics, SubscriptionMetrics, TaskMetrics, TaskTiming,
};
pub use payloads::{
    CaptureParams, CaptureResult, ClientInfo, HelloParams, MotionParams, MotionResult, MotionStep,
    OpenOptions, OpenParams, OpenResult, ResultParams, ServerInfo, StatusParams, StatusResult,
    StopParams, StopResult, SubscribeParams, SubscribeResult, TaskRecord,
};
pub use state::{ActionInfo, ClothStats, Position, ProjectDigest, SessionSnapshot, WorkerIdentity};
pub use subscription::{
    FrameEvent, SnapshotEvent, SubscribeFaultEvent, SubscriptionEvent, SubscriptionEventEnvelope,
};
pub use validation::validate_request;
pub use version::{MAX_LINE_BYTES, PROTOCOL_VERSION, WORKER_MAX_LINE_BYTES};
pub use worker::{
    WorkerCapture, WorkerCommand, WorkerCommandEnvelope, WorkerEvent, WorkerEventEnvelope,
    WorkerMotion, WorkerOpen, WorkerShutdown, WorkerStatus, WorkerStop,
};
