//! `studiod` 常驻服务入口（M1-05）。
//!
//! 用法见 `crates/studio-host/README.md`。默认前台运行；命令行参数与环境变量
//! 解析见 [`studio_host::host::config`]。

use clap::Parser;
use std::path::PathBuf;

use studio_host::host::lock::LockError;
use studio_host::host::worker_process::split_worker_command;
use studio_host::host::{config, run, ConfigOverrides, RunError};

/// AI-3D-Studio 常驻服务。
#[derive(Parser, Debug)]
#[command(name = "studiod", version, about = "AI-3D-Studio 常驻服务（M1-05）")]
struct Cli {
    /// 前台运行（默认即为前台；保留参数以对齐部署约定）。
    #[arg(long)]
    foreground: bool,
    /// 实例名（默认 `default`，或环境变量 `STUDIO_INSTANCE`）。
    #[arg(long)]
    instance: Option<String>,
    /// 运行目录（socket / 发现文件 / 锁；或 `STUDIO_RUNTIME_DIR`）。
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
    /// 直接指定端点：Unix socket 路径或 Windows 管道名（或 `STUDIO_ENDPOINT`）。
    #[arg(long)]
    endpoint: Option<String>,
    /// 会话运行 / 诊断根目录（或 `STUDIO_RUN_ROOT`）。
    #[arg(long)]
    run_root: Option<PathBuf>,
    /// 覆盖 worker 启动命令（测试 / 开发用；按空白切分为 argv）。
    #[arg(long)]
    worker_command: Option<String>,
    /// 命令有界队列容量（满则 `queue_full`）。
    #[arg(long)]
    queue_capacity: Option<usize>,
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let _ = cli.foreground;

    let overrides = ConfigOverrides {
        instance: cli.instance,
        runtime_dir: cli.runtime_dir,
        endpoint: cli.endpoint,
        run_root: cli.run_root,
        worker_command: cli.worker_command.map(|c| split_worker_command(&c)),
        queue_capacity: cli.queue_capacity,
        asset_config: None,
    };
    let config = config::resolve(overrides);

    match run(config).await {
        Ok(()) => {}
        Err(RunError::Lock(LockError::AlreadyRunning { instance, pid })) => {
            eprintln!(
                "studiod: 实例 {instance} 已由存活进程 PID {pid} 持有；拒绝接管，退出。"
            );
            std::process::exit(2);
        }
        Err(other) => {
            eprintln!("studiod: {other}");
            std::process::exit(1);
        }
    }
}
