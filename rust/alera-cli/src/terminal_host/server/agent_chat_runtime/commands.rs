//! Requests a session actor accepts, parsed from the wire payloads.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::terminal_host::host_error::{HostError, HostResult};

/// Who is calling, derived from the connection by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CallerCtx {
    /// Receipt scope: `desktop`, `cli`, `mobile:<device>`, ...
    pub scope: String,
    /// Stamped on user messages and request resolutions.
    pub actor: String,
    pub mobile: bool,
}

impl CallerCtx {
    pub(crate) fn runtime() -> Self {
        Self {
            scope: "runtime".into(),
            actor: "runtime".into(),
            mobile: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct SendInput {
    pub client_message_id: String,
    pub text: String,
    /// Attachments already validated and resolved to host paths.
    pub attachments: Vec<Value>,
    /// `auto | steer | queue`.
    pub delivery: String,
    pub model: Option<String>,
    #[serde(default)]
    pub reasoning_effort: Option<String>,
    pub interaction_mode: Option<String>,
    /// The maximum runtime mode allowed by the authenticated host caller.
    /// This is stamped by host code before an internal send and is never
    /// accepted from a desktop or mobile payload.
    #[serde(default)]
    pub runtime_mode_ceiling: Option<String>,
    /// Host-only: who sent a message that no person typed
    /// (`{kind: chatMessage|orchestrationWake|subagentWake, senderChatId?, taskIds?}`).
    /// Wire requests always leave it `None`, which records `{kind: user}`.
    pub origin: Option<Value>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct ConfigureInput {
    pub provider: Option<String>,
    pub provider_instance_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_optional_string"
    )]
    pub model: Option<Option<String>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present_optional_string"
    )]
    pub reasoning_effort: Option<Option<String>>,
    pub runtime_mode: Option<String>,
    pub interaction_mode: Option<String>,
}

fn present_optional_string<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Option::<String>::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod configure_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn serialized_configuration_preserves_omission_and_explicit_resets() {
        let omitted = serde_json::to_value(ConfigureInput::default()).unwrap();
        assert!(omitted.get("model").is_none());
        assert!(omitted.get("reasoning_effort").is_none());
        let reset = ConfigureInput {
            model: Some(None),
            reasoning_effort: Some(None),
            ..Default::default()
        };
        let encoded = serde_json::to_value(&reset).unwrap();
        assert_eq!(encoded["model"], Value::Null);
        assert_eq!(encoded["reasoning_effort"], Value::Null);
        let decoded: ConfigureInput = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.model, Some(None));
        assert_eq!(decoded.reasoning_effort, Some(None));
        let decoded: ConfigureInput = serde_json::from_value(json!({})).unwrap();
        assert_eq!(decoded.model, None);
        assert_eq!(decoded.reasoning_effort, None);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum ChatOp {
    Snapshot,
    History {
        before: String,
        limit: usize,
    },
    Send(SendInput),
    /// A send that first declines the pending approvals the sender saw, in
    /// the same actor step, so the message redirects the agent instead of
    /// waiting behind an approval nobody answers.
    SendDecliningRequests {
        input: SendInput,
        request_ids: Vec<String>,
    },
    /// Send on behalf of an authenticated chat while enforcing its mode
    /// ceiling inside the serialized session actor.
    SendWithinCeiling {
        input: SendInput,
        runtime_mode_ceiling: String,
    },
    /// Runs a mutating control operation while checking the current mode and
    /// any requested new mode inside the serialized session actor.
    WithinCeiling {
        runtime_mode_ceiling: String,
        operation: Box<ChatOp>,
    },
    QueueCancel {
        queue_id: String,
    },
    QueuePromoteToSteer {
        queue_id: String,
        turn_id: String,
    },
    ApprovalHistory {
        before: Option<String>,
        limit: usize,
    },
    TurnDiff {
        turn_id: String,
    },
    /// What `agentChat.skills` needs from the actor: the chat's agent, its
    /// working directory and the skills a live session reported.
    SkillSource,
    Fork {
        turn_id: String,
        new_chat_id: String,
        new_tab_id: String,
        title: Option<String>,
    },
    Rewind {
        turn_id: String,
    },
    NativeRewind {
        turn_id: String,
    },
    NativeRewindFiles {
        turn_id: String,
    },
    NativeFileCheckpoints {
        enabled: bool,
    },
    NativeHistoryOperation {
        operation_id: Option<String>,
    },
    NativeHistoryReconcile {
        operation_id: String,
        expected_revision: Option<i64>,
        action: String,
    },
    Delete,
    QueueEdit {
        queue_id: String,
        text: String,
    },
    /// Move one queued message to a new zero-based position.
    QueueReorder {
        queue_id: String,
        index: usize,
    },
    /// Atomically cancel one client message, removing it from the queue or
    /// interrupting its owned active turn.
    CancelMessage {
        client_message_id: String,
    },
    Interrupt {
        turn_id: Option<String>,
    },
    /// Drop the provider of a chat whose agent ignores Stop and end the
    /// running turn (`agentChatForceStopV1`).
    ForceStop {
        turn_id: Option<String>,
    },
    /// The transcript of the provider-native sub-agent a call started.
    SubagentTranscript {
        item_id: String,
    },
    /// Stop the running provider-native sub-agent a call started.
    StopSubagent {
        item_id: String,
    },
    /// The script of the workflow a call started (`agentChatWorkflowsV1`).
    WorkflowScript {
        item_id: String,
    },
    /// What one member of the workflow a call started answered.
    WorkflowAgent {
        item_id: String,
        agent_index: u64,
    },
    /// A fork's source chat and the work it did since the fork point.
    MergeBackSource,
    /// Hold a fork's work for this chat's next turn (`agentChat.mergeBack`).
    ReceiveMergeBack(super::session_merge_back::MergeBackInput),
    /// Keep a record of context another chat's work moved into this one.
    RecordTransfer(super::session_transfers::ContextTransfer),
    /// Host-only: a note the chat's next turn carries ahead of its prompt,
    /// such as the delegated tasks a person's Stop stopped.
    AddTurnNote {
        note: String,
    },
    /// Mark (`awaited`) or unmark background tasks the chat's own agent waits
    /// on, by the task ids it saw.
    AwaitBackgroundTasks {
        task_ids: Vec<String>,
        awaited: bool,
    },
    Respond {
        runtime_request_id: String,
        response: Value,
    },
    /// Host-only: open a request no native provider request backs
    /// (`secret_input`). Its answer never passes through the actor.
    OpenRuntimeRequest(super::session_runtime_requests::RuntimeRequestInput),
    /// Host-only: settle a request [ChatOp::OpenRuntimeRequest] opened.
    ResolveRuntimeRequest {
        runtime_request_id: String,
        outcome: String,
    },
    /// Host-only: whether a host-owned request is still pending.
    RuntimeRequestState {
        runtime_request_id: String,
    },
    /// `/feedback`: upload the native thread and the agent's logs to its
    /// vendor, after the person confirmed it on the client.
    Feedback {
        reason: Option<String>,
    },
    /// Start the agent's own OAuth sign-in for one of its MCP servers, the
    /// one a notice named (`agentChat.mcpSignIn`).
    McpSignIn {
        server: String,
    },
    /// Finish a pending sign-in with the address the browser landed on after
    /// approval (`agentChat.mcpSignIn.complete`).
    McpSignInComplete {
        server: String,
        callback_url: PastedCallback,
    },
    Configure(ConfigureInput),
    Rename {
        title: String,
    },
    /// A bound agent's rename (`chatOrchestration.updateTitle`): refused
    /// over a title a person set, and replaceable by later generated titles.
    RenameByAgent {
        title: String,
    },
    /// Ask AI Assist for a new title (`agentChat.regenerateTitle`). Only a
    /// person's request may replace a title a person set.
    RegenerateTitle {
        replace_user_title: bool,
    },
    /// Host-only: what the title job `job_id` produced. It lands only while
    /// that job is still the chat's pending one, and never over a title a
    /// person set unless a person asked for the job.
    ApplyGeneratedTitle {
        job_id: String,
        result: Result<String, String>,
    },
    Recover {
        mode: Option<String>,
    },
    /// `agentChat.close` and `tab.remove`: archive and stop.
    Close,
    /// Attach a fresh tab to an archived chat.
    Reopen {
        tab_id: String,
    },
    /// Workspace slept or archived: stop the provider, keep the chat open.
    Stop,
    /// Graceful host shutdown.
    Shutdown,
}

impl ChatOp {
    pub(crate) fn mutates(&self) -> bool {
        !matches!(
            self,
            ChatOp::Snapshot
                | ChatOp::History { .. }
                | ChatOp::ApprovalHistory { .. }
                | ChatOp::TurnDiff { .. }
                | ChatOp::SkillSource
                | ChatOp::NativeHistoryOperation { .. }
                | ChatOp::SubagentTranscript { .. }
                | ChatOp::WorkflowScript { .. }
                | ChatOp::WorkflowAgent { .. }
                | ChatOp::MergeBackSource
                | ChatOp::RuntimeRequestState { .. }
        )
    }
}

pub(crate) struct ChatEnvelope {
    pub op: ChatOp,
    pub ctx: CallerCtx,
    /// Client idempotency key with the verb and payload digest it covers.
    pub receipt_key: Option<ReceiptKey>,
    pub reply: oneshot::Sender<HostResult<Value>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ReceiptKey {
    pub verb: String,
    pub request_id: String,
    pub digest: String,
}

pub(crate) fn conflict(code: &str, message: impl Into<String>) -> HostError {
    HostError::conflict(code, message, serde_json::json!({}))
}

pub(crate) fn unsupported(message: impl Into<String>) -> HostError {
    conflict("unsupported", message)
}

pub(crate) fn turn_active(message: impl Into<String>) -> HostError {
    conflict("turnActive", message)
}

pub(crate) fn optional_string(payload: &Value, key: &str) -> HostResult<Option<String>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.trim().is_empty() => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(HostError::format(format!("{key} must be a string"))),
    }
}

/// `declineRequests: {requestIds}` on `agentChat.send`: the pending approvals
/// the sender saw, which the send declines before it admits the message.
pub(crate) fn decline_request_ids(payload: &Value) -> HostResult<Option<Vec<String>>> {
    let declines = match payload.get("declineRequests") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Object(declines)) => declines,
        Some(_) => return Err(HostError::format("declineRequests must be an object")),
    };
    if declines.keys().any(|key| key != "requestIds") {
        return Err(HostError::format("declineRequests only takes requestIds"));
    }
    let mut ids = Vec::new();
    for id in declines
        .get("requestIds")
        .and_then(Value::as_array)
        .ok_or_else(|| HostError::format("declineRequests.requestIds must be an array"))?
    {
        match id.as_str().map(str::trim) {
            Some(id) if !id.is_empty() => {
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_owned());
                }
            }
            _ => {
                return Err(HostError::format(
                    "declineRequests.requestIds must hold request ids",
                ))
            }
        }
    }
    if ids.is_empty() {
        return Err(HostError::format(
            "declineRequests.requestIds needs at least one request id",
        ));
    }
    Ok(Some(ids))
}

pub(crate) fn required_string(payload: &Value, key: &str) -> HostResult<String> {
    optional_string(payload, key)?.ok_or_else(|| HostError::format(format!("{key} is required")))
}

/// A pasted OAuth callback address. It carries a one-time code, so it is
/// never printed.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub(crate) struct PastedCallback(pub(crate) String);

impl std::fmt::Debug for PastedCallback {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PastedCallback(..)")
    }
}
