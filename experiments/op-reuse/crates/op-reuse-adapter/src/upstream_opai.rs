//! 实际调用上游 `op-ai` 的公开 API（唯一在本隔离工作区直接链接的上游 crate）。
//!
//! 验证点（对应 OP-STUDIO §10 对 op-ai 的提问）：
//! - `ChatProvider` 是传输无关 trait：本 crate 不发起任何网络请求、不读取模型
//!   凭据；只用上游自带的 `EchoProvider` 测试替身，外加一个本地离线实现。
//! - `ChatRequest` / `ChatDelta` / `ThinkingMode` / `EffortLevel` 等数据形状
//!   可在无宿主能力的情况下构造与遍历。
//! - 真实传输（tokio / reqwest / 子进程）按上游设计留在宿主侧，本实验不引入。

use op_ai::chat_provider::{
    ChatAttachment, ChatDelta, ChatHistoryRole, ChatProvider, ChatRequest, ChatProviderKind,
    EchoProvider, EffortLevel, StopReason, ThinkingMode,
};
use serde_json::{json, Value};

/// 本地离线提供者：实现上游 `ChatProvider` trait，返回固定脚本。
/// 证明宿主侧可以在不依赖上游内置传输的情况下接入该 trait。
struct OfflineProvider {
    label: String,
    script: Vec<ChatDelta>,
}

impl ChatProvider for OfflineProvider {
    fn provider_label(&self) -> &str {
        &self.label
    }

    fn send(&self, _request: ChatRequest) -> Box<dyn Iterator<Item = ChatDelta> + Send> {
        Box::new(self.script.clone().into_iter())
    }
}

/// 遍历一条 delta 迭代器，按类别计数并收集文本。
fn drain(iter: Box<dyn Iterator<Item = ChatDelta> + Send>) -> (Value, u32, u32, u32) {
    let mut texts: Vec<String> = Vec::new();
    let mut thinking = 0u32;
    let mut tool_use = 0u32;
    let mut errors = 0u32;
    let mut done: Option<StopReason> = None;
    for delta in iter {
        match delta {
            ChatDelta::TextDelta(t) => texts.push(t),
            ChatDelta::Thinking(_) => thinking += 1,
            ChatDelta::ToolUse { .. } => tool_use += 1,
            ChatDelta::Done { stop_reason } => done = Some(stop_reason),
            ChatDelta::Error(_) => errors += 1,
        }
    }
    let report = json!({
        "texts": texts,
        "thinking_deltas": thinking,
        "tool_use_deltas": tool_use,
        "error_deltas": errors,
        "stop_reason": match done {
            Some(StopReason::EndTurn) => "end_turn",
            Some(StopReason::Aborted) => "aborted",
            Some(StopReason::MaxTokens) => "max_tokens",
            Some(StopReason::ToolUse) => "tool_use",
            None => "none",
        },
    });
    (report, thinking, tool_use, errors)
}

/// 构造一个不携带凭据 / 附件的最小聊天请求。
fn sample_request() -> ChatRequest {
    ChatRequest {
        system_prompt: "You are a design assistant in an offline replay.".to_string(),
        user_message: "Describe the current scene in one sentence.".to_string(),
        history: vec![
            (ChatHistoryRole::User, "hello".to_string()),
            (ChatHistoryRole::Assistant, "hi".to_string()),
        ],
        max_output_tokens: 256,
        thinking: ThinkingMode::Adaptive,
        effort: EffortLevel::Low,
        attachments: Vec::new(),
        model: None,
    }
}

/// 运行 op-ai 独立调用实验，返回结构化报告。
pub fn exercise() -> Value {
    let request = sample_request();

    // 1) 上游自带 EchoProvider（测试替身）。
    let echo = EchoProvider {
        script: vec![
            ChatDelta::TextDelta("离线回放：".to_string()),
            ChatDelta::TextDelta("场景已就绪。".to_string()),
            ChatDelta::Done {
                stop_reason: StopReason::EndTurn,
            },
        ],
    };
    let (echo_report, _t, _u, _e) = drain(echo.send(request.clone()));

    // 2) 本地离线实现同样的 trait。
    let local = OfflineProvider {
        label: "local-offline".to_string(),
        script: vec![
            ChatDelta::Thinking("规划中".to_string()),
            ChatDelta::TextDelta("本地提供者回执".to_string()),
            ChatDelta::Done {
                stop_reason: StopReason::EndTurn,
            },
        ],
    };
    let (local_report, local_thinking, local_tool, local_errors) = drain(local.send(request.clone()));

    // 3) 请求形状可被读取（模型选择为空时保留提供者默认）。
    let request_shape = json!({
        "model_id": request.model_id(),
        "history_turns": request.history.len(),
        "effort": request.effort.as_str(),
        "thinking": request.thinking.as_str(),
        "attachment_count": request.attachments.len(),
    });

    let _ = ChatProviderKind::BuiltIn; // 仅确认类型可访问（不构造真实传输）；
    let _ = ChatAttachment {
        name: "x.png".to_string(),
        media_type: "image/png".to_string(),
        data: Vec::new(),
    };

    json!({
        "linked_upstream_crate": "op-ai",
        "network_access": false,
        "credentials_used": false,
        "request_shape": request_shape,
        "echo_provider": { "label": echo.provider_label(), "drain": echo_report },
        "local_offline_provider": {
            "label": local.provider_label(),
            "thinking_deltas": local_thinking,
            "tool_use_deltas": local_tool,
            "error_deltas": local_errors,
            "drain": local_report,
        },
    })
}
