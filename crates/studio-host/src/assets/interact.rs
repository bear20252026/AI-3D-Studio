//! 独立本机人工确认入口（TTY 交互）。
//!
//! 这是 M1-03 提供给 07 / 08 的真实环境准备入口：逐项单独确认，默认留空跳过，
//! 展示发布者 / 用途 / 版本 / 来源 / 条款；支持「应用我的选择」和「暂时跳过」。
//!
//! 安全约束：
//! - 非 TTY（无头 / 管道 / 服务进程）直接拒绝，绝不代替用户接受条款；
//! - 只有本入口写入本机状态文件的记录才算有效确认；
//! - 确认前不下载、不挂载、不展示预览、不应用预设。

use std::io::{BufRead, IsTerminal, Write};

use super::check::check;
use super::config::AssetConfig;
use super::consent::{ConsentDecision, ConsentStore};
use super::error::AssetError;

/// 交互结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractOutcome {
    /// 选择已写入本机记录。
    Applied {
        accepted: Vec<String>,
        skipped: Vec<String>,
    },
    /// 用户暂时跳过，未写入任何记录。
    SkippedAll,
}

/// 运行交互式确认向导。
///
/// 标准输入 / 输出任一不是 TTY 时返回 [`AssetError::NotInteractive`]。
pub fn run_interactive_console(config: &AssetConfig) -> Result<InteractOutcome, AssetError> {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    if !stdin.is_terminal() || !stdout.is_terminal() {
        return Err(AssetError::NotInteractive);
    }

    let mut store = ConsentStore::load(config)?;
    let report = check(config, &[], &store)?;

    let mut decisions: Vec<(String, ConsentDecision, String)> = Vec::new();

    for status in &report.consents {
        writeln!(stdout, "────────────────────────────────────────")?;
        writeln!(stdout, "{}", status.title)?;
        writeln!(stdout, "  发布者：{}", status.publisher)?;
        writeln!(stdout, "  用途：{}", status.purpose)?;
        writeln!(stdout, "  版本：{}", status.version)?;
        writeln!(stdout, "  来源：{}", status.source)?;
        writeln!(
            stdout,
            "  条款：{}（摘要 {}）",
            status.notice,
            &status.terms_digest[..12.min(status.terms_digest.len())]
        )?;
        writeln!(stdout, "  当前本机状态：{:?}", status.local_state)?;
        write!(stdout, "  是否接受并启用？输入 y 接受，n 或留空跳过：")?;
        stdout.flush()?;

        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        let choice = line.trim().to_lowercase();
        let decision = match choice.as_str() {
            "y" | "yes" | "接受" => ConsentDecision::Accepted,
            _ => ConsentDecision::Skipped,
        };
        decisions.push((status.id.clone(), decision, status.terms_digest.clone()));
    }

    writeln!(stdout, "────────────────────────────────────────")?;
    write!(stdout, "应用我的选择到本机记录？(y 应用 / 其他 暂时跳过)：")?;
    stdout.flush()?;
    let mut confirm = String::new();
    stdin.lock().read_line(&mut confirm)?;
    if confirm.trim().to_lowercase() != "y" && confirm.trim() != "接受" {
        return Ok(InteractOutcome::SkippedAll);
    }

    let mut accepted = Vec::new();
    let mut skipped = Vec::new();
    for (id, decision, digest) in decisions {
        let spec = super::consent::spec_by_id(&id)
            .ok_or_else(|| AssetError::Internal(format!("未知确认项：{id}")))?;
        let version = report
            .consents
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.version.as_str())
            .unwrap_or("v1");
        store.record(spec, decision, version, &digest, "studio-asset-consent");
        match decision {
            ConsentDecision::Accepted => accepted.push(id),
            ConsentDecision::Skipped => skipped.push(id),
        }
    }
    store.save(config)?;

    Ok(InteractOutcome::Applied { accepted, skipped })
}
