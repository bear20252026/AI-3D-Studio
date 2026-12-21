//! M1-10 最小适配/回放实验入口。
//!
//! 运行：`cargo run -p op-reuse-adapter [报告输出路径]`
//!
//! 输出一份 JSON 报告，包含：
//! - `upstream_opai`：对上游 op-ai 公开 API 的真实独立调用结果；
//! - `replay`：协议样例回放（状态 / 幂等 / 冲突 / 断线查询）；
//! - `analysis`：其余上游包的静态可达性结论与阻塞点。
//!
//! 边界声明：本 crate 只链接上游 `op-ai`；不引入 .op 文档类型、编辑器 UI 类型、
//! GUI 线程或编辑器进程。其余上游包的复用判断见 `analysis` 与正式报告。

mod analysis;
mod protocol;
mod replay;
mod upstream_opai;

use serde_json::Value;

fn main() {
    let report = serde_json::json!({
        "experiment": "m1-10-op-reuse",
        "upstream_commit": "17fce0da52bb8492b5b472f90f0ba67837bcfbe0",
        "linked_upstream_crates": ["op-ai"],
        "boundary": {
            "imports_op_document_types": false,
            "imports_editor_ui_types": false,
            "requires_gui_thread": false,
            "spawns_editor_process": false,
        },
        "upstream_opai": upstream_opai::exercise(),
        "replay": replay::replay(),
        "analysis": analysis::analysis(),
    });

    let text = serde_json::to_string_pretty(&report).expect("report serialization");

    // 可选：把报告写到文件（便于归档到 evidence/adapter/）。
    if let Some(path) = std::env::args().nth(1) {
        if let Some(parent) = std::path::Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(&path, &text);
    }

    println!("{text}");

    // 回放任一失败即以非零退出，便于 CI / 脚本判定。
    let replay_passed = report
        .pointer("/replay/all_passed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    if !replay_passed {
        eprintln!("REPLAY FAILED: see /replay/scenarios in the report");
        std::process::exit(1);
    }
}

/// 保留 Value 引用避免未用告警（分析模块直接返回 Value）。
#[allow(dead_code)]
fn _type_check(_: &Value) {}
