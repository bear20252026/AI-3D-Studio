//! M3 MCP 服务：stdio 上的 JSON-RPC 2.0，工具发现（`tools/list`）与调用（`tools/call`）
//! 直接读取 `studio_commands::registry()`，与 CLI / Python SDK 共享同一份 `commands.json`。
//!
//! 用法：`studio-mcp [--root <工作目录>] [--endpoint <host Unix socket>]`
//! stdout 只输出 JSON-RPC 消息，诊断信息写 stderr。

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use serde_json::{json, Value};

use studio_commands::{execute_tool, find, registry, validate_args};

fn main() {
    let mut root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let mut endpoint: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                if let Some(v) = args.next() {
                    root = PathBuf::from(v);
                }
            }
            "--endpoint" => {
                endpoint = args.next();
            }
            "--help" | "-h" => {
                eprintln!("studio-mcp [--root DIR] [--endpoint UNIX_SOCKET]\nstdio JSON-RPC 2.0 MCP server (tools/list, tools/call)");
                return;
            }
            other => eprintln!("studio-mcp: 忽略未知参数 {other}"),
        }
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let _ = writeln!(
                    out,
                    "{}",
                    json!({"jsonrpc":"2.0","id":Value::Null,"error":{"code":-32700,"message":format!("Parse error: {e}")}})
                );
                let _ = out.flush();
                continue;
            }
        };
        let id = req.get("id").cloned();
        let method = req.get("method").and_then(Value::as_str).unwrap_or("");
        // 通知（无 id）不需要响应。
        if id.is_none() {
            continue;
        }
        let id = id.unwrap_or(Value::Null);
        let response = match method {
            "initialize" => json!({"jsonrpc":"2.0","id":id,"result":{
                "protocolVersion":"2024-11-05",
                "capabilities":{"tools":{}},
                "serverInfo":{"name":"ai3d-studio","version":env!("CARGO_PKG_VERSION")},
                "instructions":"AI-3D-Studio M3 unified commands. tools/list uses crates/studio-commands/commands.json shared with CLI and Python SDK; host tools require --endpoint."
            }}),
            "ping" => json!({"jsonrpc":"2.0","id":id,"result":{}}),
            "tools/list" => {
                let tools: Vec<Value> = registry().commands.iter().map(|c| json!({
                    "name": c.name,
                    "description": c.description,
                    "inputSchema": c.input_schema,
                    "annotations": {"readOnlyHint": !c.mutating, "destructiveHint": false, "openWorldHint": c.transport == "host"},
                    "x-studio-transport": c.transport,
                })).collect();
                json!({"jsonrpc":"2.0","id":id,"result":{"tools":tools}})
            }
            "tools/call" => {
                let params = req.get("params").cloned().unwrap_or(Value::Null);
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = match find(name) {
                    None => Err(studio_commands::CommandError::new(
                        "unknown_tool",
                        format!("未知工具: {name}"),
                    )),
                    Some(spec) => validate_args(spec, &arguments)
                        .and_then(|_| execute_tool(&root, endpoint.as_deref(), name, &arguments)),
                };
                match result {
                    Ok(value) => json!({"jsonrpc":"2.0","id":id,"result":{
                        "content":[{"type":"text","text": serde_json::to_string(&value).unwrap_or_default()}],
                        "structuredContent": value,
                        "isError": false
                    }}),
                    Err(err) => {
                        let payload = json!({"error":{"code":err.code,"message":err.message,"details":err.details}});
                        json!({"jsonrpc":"2.0","id":id,"result":{
                            "content":[{"type":"text","text": serde_json::to_string(&payload).unwrap_or_default()}],
                            "isError": true
                        }})
                    }
                }
            }
            other => {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":format!("Method not found: {other}")}})
            }
        };
        let _ = writeln!(
            out,
            "{}",
            serde_json::to_string(&response).unwrap_or_default()
        );
        let _ = out.flush();
    }
}
