//! 独立本机人工确认入口（极薄壳）。
//!
//! 仅调用 `studio_host::assets` 的 TTY 交互确认函数；非 TTY 环境拒绝运行。
//! 供 07 在真实环境准备阶段使用，08 观察窗口完成前作为本机确认入口。
//!
//! 用法：
//! ```text
//! studio-asset-consent            # 逐项确认，应用选择写入本机状态文件
//! ```
//!
//! 退出码：0 已应用或全部跳过；2 非交互环境（无 TTY）拒绝；1 其他错误。

use std::process::ExitCode;

use studio_host::assets::{run_interactive_console, AssetConfig, AssetError};

fn main() -> ExitCode {
    let config = AssetConfig::default();
    match run_interactive_console(&config) {
        Ok(outcome) => {
            println!("{outcome:?}");
            ExitCode::SUCCESS
        }
        Err(AssetError::NotInteractive) => {
            eprintln!("拒绝在非交互（无 TTY）环境代替用户确认条款；请在本机终端运行。");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("确认入口失败：{e}");
            ExitCode::FAILURE
        }
    }
}
