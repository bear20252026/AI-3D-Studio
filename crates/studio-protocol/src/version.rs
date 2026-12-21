//! 协议版本与传输常量。

/// 当前实现的会话协议主版本号。
///
/// 信封中的 `protocol_version` 必须等于该值；不等时服务端返回
/// `protocol_version_mismatch`。次要的、向后兼容的扩展不升高主版本号；
/// 不兼容变更必须升高主版本号并在 `details.supported_versions` 列出可支持版本。
pub const PROTOCOL_VERSION: u32 = 1;

/// 命令通道单行 JSON 的最大字节数（UTF-8）。
///
/// 逐行 NDJSON 帧：一行一条 UTF-8 JSON，换行分隔。超过该长度的内容
/// （例如大段诊断）必须写入文件，信封中只传文件路径，不在命令通道传
/// Base64 或大块文本。
pub const MAX_LINE_BYTES: u32 = 64 * 1024;

/// 工作进程（host ↔ Node）协议流同样使用 NDJSON：协议消息走 stdout 逐行 JSON，
/// 诊断日志走 stderr，两条流互不混用。
pub const WORKER_MAX_LINE_BYTES: u32 = 64 * 1024;
