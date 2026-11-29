//! Verbs that have the live provider act outside a turn: Codex `/feedback`
//! uploads (`agentChatFeedbackV1`) and an MCP server's sign-in from its
//! warning (`agentChatMcpSignInV1`).

use serde_json::Value;

use crate::terminal_host::host_error::HostResult;

use super::agent_chat_deferred::receipt;
use super::agent_chat_runtime::commands::{optional_string, required_string, CallerCtx, ChatOp};
use super::agent_chat_runtime::AgentChatRuntime;

pub(super) async fn dispatch(
    runtime: AgentChatRuntime,
    request_type: &str,
    payload: &Value,
    ctx: CallerCtx,
) -> HostResult<Value> {
    match request_type {
        "agentChat.feedback" => {
            let request_id = required_string(payload, "requestId")?;
            runtime
                .command(
                    &required_string(payload, "chatId")?,
                    ChatOp::Feedback {
                        reason: optional_string(payload, "reason")?,
                    },
                    ctx,
                    Some(receipt(&request_id, request_type, payload)),
                )
                .await
        }
        "agentChat.mcpSignIn" => {
            let request_id = required_string(payload, "requestId")?;
            runtime
                .command(
                    &required_string(payload, "chatId")?,
                    ChatOp::McpSignIn {
                        server: required_string(payload, "server")?,
                    },
                    ctx,
                    Some(receipt(&request_id, request_type, payload)),
                )
                .await
        }
        _ => {
            super::agent_chat_relationship_requests::dispatch(runtime, request_type, payload, ctx)
                .await
        }
    }
}
