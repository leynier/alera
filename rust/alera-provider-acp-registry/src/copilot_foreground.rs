//! Copilot's foreground work, after T3 Code `7903b487ba`: Copilot holds
//! `session/prompt` open while an attached async shell runs
//! (github/copilot-cli#5293), so its run ends on the root `assistant.idle`
//! that follows an `assistant.turn_start`, not on the prompt's response.

use alera_provider_protocol::{EventKind, ProviderEvent};
use serde_json::{json, Value};

const COPILOT_SESSION_EVENT: &str = "github.com/copilot/sessionEvent";

/// The session events Alera asks Copilot for in `clientCapabilities._meta`.
pub(crate) fn copilot_client_capabilities_meta() -> Value {
    json!({"github.com/copilot": {"events": [
        "subagent.started",
        "subagent.completed",
        "subagent.failed",
        "assistant.message_delta",
        "assistant.reasoning_delta",
        "session.compaction_complete",
        "assistant.turn_start",
        "assistant.idle",
        "tool.execution_start",
    ]}})
}

#[derive(Debug, Default)]
pub(crate) struct CopilotForeground {
    /// The root reported work since the running prompt was sent, so its next
    /// idle ends that prompt's run and an earlier prompt's idle cannot.
    work_seen: bool,
}

impl CopilotForeground {
    pub(crate) fn turn_started(&mut self) {
        self.work_seen = false;
    }

    /// Whether `event` is the root's idle after its foreground work.
    pub(crate) fn ends_run(&mut self, event: &ProviderEvent) -> bool {
        if event.turn_id.is_none()
            || !matches!(&event.kind, EventKind::Unknown(name) if !name.starts_with("acp.foreign-session"))
        {
            return false;
        }
        let Some(params) = event
            .raw
            .as_ref()
            .filter(|raw| raw.method.as_deref() == Some(COPILOT_SESSION_EVENT))
            .and_then(|raw| raw.payload.get("params"))
        else {
            return false;
        };
        let aborted = params.pointer("/data/aborted") == Some(&Value::Bool(true));
        if params.get("agentId").is_some() || aborted {
            return false;
        }
        match params.get("type").and_then(Value::as_str) {
            Some("assistant.turn_start") => {
                self.work_seen = true;
                false
            }
            Some("assistant.idle") if self.work_seen => {
                self.work_seen = false;
                true
            }
            _ => false,
        }
    }
}
