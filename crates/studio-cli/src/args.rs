//! 命令行参数定义（clap derive）。

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use studio_protocol::ids::SessionId;

/// `studio` —— AI-3D-Studio 命令行（Studio 协议 v1）。
///
/// stdout 只输出机器可读 JSON；诊断与提示写 stderr。退出码表见
/// `tests/cli/README.md` 与 `crates/studio-cli/src/exit.rs`。
#[derive(Parser, Debug)]
#[command(name = "studio", version, about = "通过 Studio 协议 v1 访问 studiod 的命令行", long_about = None)]
pub struct Cli {
    /// 本次请求 ID；可复用于只读请求的安全重试。默认自动生成。
    /// 注意：`result --request-id` 是按原请求 ID 查询结果，二者含义不同。
    #[arg(long, env = "STUDIO_REQUEST_ID")]
    pub request_id: Option<String>,

    #[command(flatten)]
    pub conn: ConnOpts,
    #[command(subcommand)]
    pub command: Command,
}

/// 全局连接 / 输出选项。
#[derive(Args, Debug)]
pub struct ConnOpts {
    /// 实例名（环境变量 STUDIO_INSTANCE，默认 `default`）。
    #[arg(
        long,
        env = "STUDIO_INSTANCE",
        global = true,
        default_value = "default"
    )]
    pub instance: String,

    /// 直接指定端点（Unix socket 路径或 Windows 管道名）；优先于发现文件。
    #[arg(long, env = "STUDIO_ENDPOINT", global = true)]
    pub endpoint: Option<String>,

    /// 单次请求超时（毫秒）。
    #[arg(long, env = "STUDIO_TIMEOUT_MS", global = true)]
    pub timeout_ms: Option<u64>,

    /// 单次请求超时（秒，`--timeout-ms` 的替代形式）。
    #[arg(long, global = true)]
    pub timeout: Option<u64>,

    /// 保留项：输出始终为 JSON；该标志仅为兼容调用方接受。
    #[arg(long, default_value = "true", global = true)]
    pub json: bool,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// 打开（或复用）工程会话，立即返回任务号。
    Open {
        /// 工程路径（`.humanoit`）。
        project_path: String,
        /// 会话名（环境变量 STUDIO_SESSION）；缺省回退 `default`。
        #[arg(long)]
        session: Option<String>,
        /// 已载入且内容一致时复用（默认行为；与 `--no-reuse` 二选一）。
        #[arg(long = "reuse", action = clap::ArgAction::SetTrue)]
        reuse: bool,
        /// 显式不复用已载入工程。
        #[arg(long = "no-reuse", action = clap::ArgAction::SetTrue)]
        no_reuse: bool,
        /// 本次接受的确认项 ID，逗号分隔，可重复传入。
        #[arg(long = "accepted-consents", value_delimiter = ',')]
        accepted_consents: Vec<String>,
        /// 初始视角 / 命名机位。
        #[arg(long)]
        view: Option<String>,
    },
    /// 读取最近状态快照（浏览器忙时也须响应）。
    Status {
        /// 会话名（环境变量 STUDIO_SESSION）。
        #[arg(long)]
        session: Option<String>,
        /// 附带内容，逗号分隔：state / worker / project / frame。
        #[arg(long, value_delimiter = ',')]
        include: Vec<String>,
    },
    /// 提交动作时序任务（walk / run / jump / land 等）。
    Motion {
        /// 会话名（环境变量 STUDIO_SESSION）。
        #[arg(long)]
        session: Option<String>,
        /// 动作名逗号序列，如 `walk,run,jump,land`。
        #[arg(long = "sequence", value_delimiter = ',')]
        sequence: Vec<String>,
        /// 显式步 `action:duration_ms[:blend_ms]`，可重复传入。
        #[arg(long = "step")]
        steps: Vec<String>,
        /// `MotionStep[]` JSON 文件路径（提供后整体替换序列）。
        #[arg(long = "steps-file")]
        steps_file: Option<PathBuf>,
        /// 物理扰动随机种子。
        #[arg(long)]
        seed: Option<u64>,
        /// 执行期间锁定视角。
        #[arg(long)]
        view: Option<String>,
    },
    /// 抓取无损 PNG，返回文件位置与元数据（不传帧字节 / Base64）。
    Capture {
        /// 会话名（环境变量 STUDIO_SESSION）。
        #[arg(long)]
        session: Option<String>,
        /// 视角 / 命名机位；缺省当前相机。
        #[arg(long)]
        view: Option<String>,
        /// 输出宽度（像素）；缺省原尺寸。
        #[arg(long)]
        width: Option<u32>,
        /// 输出高度（像素）；缺省原尺寸。
        #[arg(long)]
        height: Option<u32>,
        /// 目标对象 ID（`obj:<namespace>:<id>`），逗号分隔；M1 仅透传预留。
        #[arg(long = "target-object", value_delimiter = ',')]
        target_objects: Vec<String>,
    },
    /// 显式停止指定会话（关闭页面与工作进程树）。
    Stop {
        /// 会话名（环境变量 STUDIO_SESSION）。
        #[arg(long)]
        session: Option<String>,
        /// 停止原因（记入诊断）。
        #[arg(long)]
        reason: Option<String>,
    },
    /// 按任务号或原请求 ID 查询留存结果（二者至少其一）。
    Result {
        /// 任务号 `task-<n>`。
        #[arg(long = "task-id")]
        task_id: Option<String>,
        /// 原请求 ID（响应丢失后凭它回放）。
        #[arg(long = "request-id")]
        by_request_id: Option<String>,
    },
    /// 握手 / 版本协商与服务信息。
    Hello,
    /// 列出 CLI / MCP / Python SDK 共享的统一命令定义（M3）。
    Commands,
    /// 调用统一命令层中的本地命令（几何 / revision / 隔离脚本 / 演示）。
    Tool {
        /// 命令名，例如 `demo.sword_lifecycle`、`geometry.add_sword`、`revision.commit`、`script.run`。
        name: String,
        /// 参数 JSON 字符串。
        #[arg(long, conflicts_with = "params_file")]
        params: Option<String>,
        /// 参数 JSON 文件路径。
        #[arg(long = "params-file")]
        params_file: Option<PathBuf>,
        /// 本地工作根目录（相对文件路径的基准；默认当前目录）。
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// 读取 host 性能 / 稳定性指标快照（M2：任务耗时、队列、帧、内存、恢复统计）。
    Metrics {
        /// 是否包含逐任务耗时明细（默认包含）。
        #[arg(long = "no-tasks", action = clap::ArgAction::SetFalse, default_value_t = true)]
        include_tasks: bool,
        /// 返回的耗时明细上限（默认 100）。
        #[arg(long)]
        history_limit: Option<usize>,
    },
    /// 订阅状态 / 最新帧 / 故障事件；保持连接直到 Ctrl-C 或对端关闭。
    Subscribe {
        /// 会话名（环境变量 STUDIO_SESSION）。
        #[arg(long)]
        session: Option<String>,
        /// 主题逗号分隔：state / frame / fault。
        #[arg(long, value_delimiter = ',', default_value = "state,frame,fault")]
        topics: Vec<String>,
        /// 订阅建立后立即推送一次当前最新快照。
        #[arg(long = "include-latest", action = clap::ArgAction::SetTrue)]
        include_latest: bool,
    },
}

/// 解析会话名：参数 > 环境变量 `STUDIO_SESSION`；校验协议 ID 格式。
///
/// `required = true` 时缺失返回错误；否则返回 `None`（hello / result / open 回退场景）。
pub fn resolve_session(opt: &Option<String>, required: bool) -> Result<Option<SessionId>, String> {
    let raw = opt
        .clone()
        .or_else(|| std::env::var("STUDIO_SESSION").ok())
        .filter(|v| !v.is_empty());
    match raw {
        Some(raw) => Ok(Some(SessionId::try_from(raw).map_err(|e| e)?)),
        None => {
            if required {
                Err("缺少会话名：请通过 --session 或环境变量 STUDIO_SESSION 提供".to_string())
            } else {
                Ok(None)
            }
        }
    }
}
