//! `studio` 命令行入口（M1-06 / Issue #6）。
//!
//! 行为约定：
//!
//! * stdout 只输出协议 JSON（成功信封 / 错误信封）；诊断写 stderr；
//! * 每次命令新建连接（订阅除外）；进程退出只关闭自身连接，不停止后台会话；
//! * 写操作响应丢失时不重发，按原 `request_id` 查 `result`（见 `client.rs`）。

mod args;
mod client;
mod endpoint;
mod exit;
mod motion;
mod request_id;
mod transport;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use serde_json::{json, Value};

use studio_protocol::enums::Method;
use studio_protocol::envelope::RequestEnvelope;
use studio_protocol::ids::{RequestId, TargetObjectId};
use studio_protocol::version::PROTOCOL_VERSION;

use args::{Cli, Command, ConnOpts};
use client::{CliOutcome, Client, PreparedRequest};
use endpoint::{resolve, Endpoint};
use exit::{error_envelope, local_code, stderr_hint, write_stdout_json, EXIT_OK};
use transport::Connection;

const DEFAULT_TIMEOUT_MS: u64 = 10_000;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            // 帮助 / 版本信息退出码 0；其余用法错误退出码 2。
            let code = match err.kind() {
                clap::error::ErrorKind::DisplayHelp | clap::error::ErrorKind::DisplayVersion => {
                    ExitCode::SUCCESS
                }
                _ => ExitCode::from(exit::EXIT_USAGE as u8),
            };
            err.print().ok();
            return code;
        }
    };

    let request_id = match resolve_request_id(&cli.request_id) {
        Ok(id) => id,
        Err(e) => {
            let outcome = usage_outcome(None, &e);
            emit(&outcome);
            return ExitCode::from(outcome.exit_code as u8);
        }
    };

    // M3：统一命令清单与本地命令不依赖 host 连接，直接输出机器可读 JSON 信封。
    if let Some(code) = handle_local(&cli, &request_id) {
        return code;
    }

    let endpoint = resolve(cli.conn.endpoint.as_deref(), &cli.conn.instance);
    let timeout = resolve_timeout(&cli.conn);

    let prepared = match dispatch(&cli, request_id).await {
        Ok(p) => p,
        Err(outcome) => {
            emit(&outcome);
            return ExitCode::from(outcome.exit_code as u8);
        }
    };

    let outcome = if matches!(prepared.method, Method::Subscribe) {
        run_subscribe(prepared, endpoint, timeout).await
    } else {
        Client::new(endpoint, timeout).call(prepared).await
    };

    emit(&outcome);
    ExitCode::from(outcome.exit_code as u8)
}

/// M3 本地命令：`commands` 与 `tool`。返回 `Some(exit)` 表示已处理并输出 JSON。
fn handle_local(cli: &Cli, request_id: &RequestId) -> Option<ExitCode> {
    match &cli.command {
        Command::Commands => {
            let outcome = CliOutcome {
                exit_code: EXIT_OK,
                envelope: exit::success_envelope(request_id, studio_commands::registry_value()),
                hint: None,
            };
            emit(&outcome);
            Some(ExitCode::from(outcome.exit_code as u8))
        }
        Command::Tool {
            name,
            params,
            params_file,
            root,
        } => {
            let parsed = (|| -> Result<Value, String> {
                match (params, params_file) {
                    (Some(raw), None) => serde_json::from_str::<Value>(raw)
                        .map_err(|e| format!("--params 不是合法 JSON: {e}")),
                    (None, Some(file)) => {
                        let bytes =
                            std::fs::read(file).map_err(|e| format!("读取参数文件失败: {e}"))?;
                        serde_json::from_slice::<Value>(&bytes)
                            .map_err(|e| format!("参数文件不是合法 JSON: {e}"))
                    }
                    (None, None) => Ok(json!({})),
                    (Some(_), Some(_)) => Err("--params 与 --params-file 不能同时使用".into()),
                }
            })();
            let base = root
                .clone()
                .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
            let outcome = match parsed {
                Err(message) => CliOutcome {
                    exit_code: exit::EXIT_USAGE,
                    envelope: error_envelope(
                        Some(request_id),
                        local_code::INVALID_ARGUMENT,
                        &message,
                        false,
                        None,
                    ),
                    hint: Some(message),
                },
                Ok(params) => match studio_commands::execute_local(&base, name, &params) {
                    Ok(result) => CliOutcome {
                        exit_code: EXIT_OK,
                        envelope: exit::success_envelope(request_id, result),
                        hint: None,
                    },
                    Err(err) => {
                        let envelope = error_envelope(
                            Some(request_id),
                            &err.code,
                            &err.message,
                            false,
                            Some(err.details),
                        );
                        CliOutcome {
                            exit_code: exit::EXIT_SERVICE_ERROR,
                            envelope,
                            hint: Some(err.message),
                        }
                    }
                },
            };
            emit(&outcome);
            Some(ExitCode::from(outcome.exit_code as u8))
        }
        _ => None,
    }
}

/// 构建待发请求；本地参数错误时直接返回失败信封。
async fn dispatch(cli: &Cli, request_id: RequestId) -> Result<PreparedRequest, CliOutcome> {
    match &cli.command {
        Command::Commands | Command::Tool { .. } => Err(usage_outcome(
            Some(request_id.clone()),
            "本地命令应已由 handle_local 处理",
        )),

        Command::Hello => {
            let params = json!({
                "client_protocol_version": PROTOCOL_VERSION,
                "client": {
                    "name": "studio-cli",
                    "version": env!("CARGO_PKG_VERSION"),
                },
            });
            Ok(prepare(Method::Hello, None, params, request_id, false))
        }

        Command::Open {
            project_path,
            session,
            reuse,
            no_reuse,
            accepted_consents,
            view,
        } => {
            let session_id = args::resolve_session(session, false)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .unwrap_or_else(|| "default".try_into().expect("default session id"));
            let reuse = match no_reuse {
                true => Some(false),
                false => reuse.then_some(true),
            };
            let mut params = json!({
                "project_path": project_path,
                "accepted_consents": accepted_consents,
            });
            if let Some(reuse) = reuse {
                params["reuse"] = json!(reuse);
            }
            if let Some(view) = view {
                params["options"] = json!({ "view": view });
            }
            Ok(prepare(
                Method::Open,
                Some(session_id),
                params,
                request_id,
                true,
            ))
        }

        Command::Status { session, include } => {
            let session_id = args::resolve_session(session, true)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .expect("required session");
            let mut params = json!({});
            if !include.is_empty() {
                params["include"] = json!(include);
            }
            Ok(prepare(
                Method::Status,
                Some(session_id),
                params,
                request_id,
                false,
            ))
        }

        Command::Motion {
            session,
            sequence,
            steps,
            steps_file,
            seed,
            view,
        } => {
            let session_id = args::resolve_session(session, true)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .expect("required session");
            let sequence = motion::build_sequence(sequence, steps, steps_file.as_deref())
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?;
            let mut params = json!({ "sequence": sequence });
            if let Some(seed) = seed {
                params["seed"] = json!(seed);
            }
            if let Some(view) = view {
                params["view"] = json!(view);
            }
            Ok(prepare(
                Method::Motion,
                Some(session_id),
                params,
                request_id,
                true,
            ))
        }

        Command::Capture {
            session,
            view,
            width,
            height,
            target_objects,
        } => {
            let session_id = args::resolve_session(session, true)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .expect("required session");
            if *width == Some(0) {
                return Err(usage_outcome(Some(request_id.clone()), "width 不能为 0"));
            }
            if *height == Some(0) {
                return Err(usage_outcome(Some(request_id.clone()), "height 不能为 0"));
            }
            let targets: Vec<studio_protocol::ids::TargetObjectId> = target_objects
                .iter()
                .map(|s| TargetObjectId::try_from(s.to_string()).map_err(|e| e))
                .collect::<Result<_, _>>()
                .map_err(|e: String| usage_outcome(Some(request_id.clone()), &e))?;
            let mut params = json!({ "target_object_ids": targets });
            if let Some(view) = view {
                params["view"] = json!(view);
            }
            if let Some(w) = width {
                params["width"] = json!(w);
            }
            if let Some(h) = height {
                params["height"] = json!(h);
            }
            Ok(prepare(
                Method::Capture,
                Some(session_id),
                params,
                request_id,
                true,
            ))
        }

        Command::Stop { session, reason } => {
            let session_id = args::resolve_session(session, true)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .expect("required session");
            let mut params = json!({});
            if let Some(reason) = reason {
                params["reason"] = json!(reason);
            }
            Ok(prepare(
                Method::Stop,
                Some(session_id),
                params,
                request_id,
                true,
            ))
        }

        Command::Result {
            task_id,
            by_request_id,
        } => {
            let has_task = task_id.as_ref().is_some_and(|s| !s.is_empty());
            let has_req = by_request_id.as_ref().is_some_and(|s| !s.is_empty());
            if !has_task && !has_req {
                return Err(usage_outcome(
                    Some(request_id.clone()),
                    "result 必须提供 --task-id 或 --request-id 之一",
                ));
            }
            let mut params = json!({});
            if let Some(task) = task_id {
                params["task_id"] = json!(task);
            }
            if let Some(req) = by_request_id {
                params["request_id"] = json!(req);
            }
            Ok(prepare(Method::Result, None, params, request_id, false))
        }

        Command::Metrics {
            include_tasks,
            history_limit,
        } => {
            let mut params = json!({ "include_tasks": include_tasks });
            if let Some(limit) = history_limit {
                params["history_limit"] = json!(limit);
            }
            Ok(prepare(Method::Metrics, None, params, request_id, false))
        }

        Command::Subscribe {
            session,
            topics,
            include_latest,
        } => {
            let session_id = args::resolve_session(session, true)
                .map_err(|e| usage_outcome(Some(request_id.clone()), &e))?
                .expect("required session");
            let mut params = json!({ "topics": topics });
            if *include_latest {
                params["include_latest"] = json!(true);
            }
            Ok(prepare(
                Method::Subscribe,
                Some(session_id),
                params,
                request_id,
                false,
            ))
        }
    }
}

fn prepare(
    method: Method,
    session: Option<studio_protocol::ids::SessionId>,
    params: Value,
    request_id: RequestId,
    side_effect: bool,
) -> PreparedRequest {
    PreparedRequest {
        method,
        session,
        params,
        request_id,
        side_effect,
    }
}

/// 订阅：保持握手连接，把事件流原样作为 NDJSON 打印到 stdout，直到
/// Ctrl-C、对端关闭或读取出错。
async fn run_subscribe(req: PreparedRequest, endpoint: Endpoint, timeout: Duration) -> CliOutcome {
    let envelope = RequestEnvelope::new(
        req.request_id.clone(),
        req.session.clone(),
        req.method,
        req.params.clone(),
    );

    let mut conn = match Connection::connect(&endpoint, timeout).await {
        Ok(c) => c,
        Err(e) => {
            return CliOutcome {
                exit_code: exit::EXIT_DAEMON_UNAVAILABLE,
                envelope: error_envelope(
                    Some(&req.request_id),
                    local_code::DAEMON_UNAVAILABLE,
                    &format!("无法连接后台服务（{}）：{e}", endpoint.describe()),
                    true,
                    Some(json!({ "endpoint": endpoint.describe() })),
                ),
                hint: Some("后台不可达".into()),
            };
        }
    };

    let line = match serde_json::to_string(&envelope) {
        Ok(l) => l,
        Err(e) => {
            return usage_outcome(
                Some(req.request_id.clone()),
                &format!("信封序列化失败: {e}"),
            );
        }
    };
    if let Err(e) = conn.write_line(&line).await {
        return CliOutcome {
            exit_code: exit::EXIT_DAEMON_UNAVAILABLE,
            envelope: error_envelope(
                Some(&req.request_id),
                local_code::DAEMON_UNAVAILABLE,
                &format!("写入连接失败: {e}"),
                true,
                None,
            ),
            hint: Some("后台不可达".into()),
        };
    }

    let resp = match conn.read_response(&req.request_id, timeout).await {
        Ok(r) => r,
        Err(e) => {
            return CliOutcome {
                exit_code: exit::EXIT_RESULT_UNKNOWN,
                envelope: error_envelope(
                    Some(&req.request_id),
                    local_code::TIMEOUT,
                    &format!("订阅响应失败: {e}"),
                    true,
                    None,
                ),
                hint: Some("订阅响应失败".into()),
            };
        }
    };

    if resp.protocol_version != PROTOCOL_VERSION {
        return CliOutcome {
            exit_code: exit::EXIT_PROTOCOL_MISMATCH,
            envelope: error_envelope(
                Some(&req.request_id),
                local_code::PROTOCOL_VERSION_MISMATCH,
                format!(
                    "响应协议版本 {} 不受支持，本客户端协议版本 {PROTOCOL_VERSION}",
                    resp.protocol_version
                ),
                false,
                Some(json!({ "supported_versions": [PROTOCOL_VERSION] })),
            ),
            hint: Some("协议版本不匹配".into()),
        };
    }

    if !resp.ok {
        let body = resp.error.unwrap_or(studio_protocol::error::ErrorBody::new(
            studio_protocol::enums::ErrorCode::Internal,
            "响应缺少错误体",
        ));
        let code_str = serde_json::to_string(&body.code)
            .unwrap_or_else(|_| "\"internal\"".into())
            .trim_matches('"')
            .to_string();
        return CliOutcome {
            exit_code: exit::exit_for_protocol(&body.code),
            envelope: error_envelope(
                Some(&req.request_id),
                &code_str,
                &body.message,
                body.retryable,
                body.details
                    .as_ref()
                    .map(|d| serde_json::to_value(d).unwrap_or(Value::Null)),
            ),
            hint: Some(body.message),
        };
    }

    // 握手成功信封先上 stdout；随后事件流逐行输出。
    let result = resp.result.unwrap_or(Value::Null);
    let ok_envelope = exit::success_envelope(&req.request_id, result);
    let _ = write_stdout_json(&ok_envelope);

    let mut line = String::new();
    loop {
        match conn.read_line(&mut line).await {
            Ok(0) => break, // 对端关闭
            Ok(_) => {
                let trimmed = line.trim().to_string();
                if !trimmed.is_empty() {
                    println!("{trimmed}");
                }
            }
            Err(e) => {
                stderr_hint(&format!("事件流读取失败: {e}"));
                break;
            }
        }
    }

    CliOutcome {
        exit_code: EXIT_OK,
        envelope: ok_envelope,
        hint: None,
    }
}

fn resolve_request_id(spec: &Option<String>) -> Result<RequestId, String> {
    match spec {
        Some(s) => request_id::parse(s),
        None => Ok(request_id::generate()),
    }
}

fn resolve_timeout(conn: &ConnOpts) -> Duration {
    let ms = conn
        .timeout_ms
        .or_else(|| conn.timeout.map(|s| s.saturating_mul(1000)))
        .or_else(|| {
            std::env::var("STUDIO_TIMEOUT_MS")
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
        })
        .unwrap_or(DEFAULT_TIMEOUT_MS);
    Duration::from_millis(ms)
}

fn usage_outcome(request_id: Option<RequestId>, message: &str) -> CliOutcome {
    let envelope = error_envelope(
        request_id.as_ref(),
        local_code::INVALID_ARGUMENT,
        message,
        false,
        None,
    );
    CliOutcome {
        exit_code: exit::EXIT_USAGE,
        envelope,
        hint: Some(message.to_string()),
    }
}

fn emit(outcome: &CliOutcome) {
    let _ = write_stdout_json(&outcome.envelope);
    if let Some(hint) = &outcome.hint {
        stderr_hint(hint);
    }
}
