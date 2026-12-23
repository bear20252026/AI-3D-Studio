//! M4 反馈循环基础库。
//!
//! - [`mesh`]：网格三角形相交、顶点穿透、持续帧与受影响顶点检测；
//! - [`camera`]：原画机位对齐检查与多视角无头软件渲染（PNG）；
//! - [`diff`]：修改前后 PNG / 网格 / 碰撞差异；
//! - [`visual`]：视觉评审接口（未配置时明确 `status=not_executed` + `reason`）；
//! - [`feedback`]：每轮从最新候选重新抓图、原动作 + 保留动作复测、失败候选回退。
//!
//! 软件渲染用于 Linux 可复现验证，不等价于原版 WebGL 外观；真机保真对照需后续在 BEAR 运行。

pub mod camera;
pub mod diff;
pub mod feedback;
pub mod mesh;
pub mod visual;

pub use camera::{
    align_camera, canonical_views, render_document_png, render_mesh_png, CameraAlignment,
    CameraSpec, RenderOutput,
};
pub use diff::{collision_delta, diff_images, diff_mesh, CollisionDelta, ImageDiff, MeshDiff};
pub use feedback::{
    document_from_state, evaluate_feedback_round, report_summary, save_round_report, ActionResult,
    ActionSpec, FeedbackConfig, FeedbackReport, GeometryDetection, ImageDiffTotals,
};
pub use mesh::{
    detect_pair, evaluate_sequence, object_triangles, translate_object, CollisionHit,
    CollisionResult, FrameCollision, FrameScene, SequenceCollisionReport,
};
pub use visual::{
    visual_endpoint_configured, visual_reviewer_from_env, HttpVisualReviewer, StaticVisualReviewer,
    UnconfiguredVisualReviewer, VisualIssue, VisualReviewReport, VisualReviewStatus,
    VisualReviewer,
};
