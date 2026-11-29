use crate::provider::PiProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{EventKind, Provider, ProviderEvent, RawEvent, RequestId};
use serde_json::{json, Value};

pub(crate) fn prompt_failed<T: JsonTransport>(
    provider: &PiProvider<T>,
    message: Value,
) -> ProviderEvent {
    let error_message = message
        .get("errorMessage")
        .and_then(Value::as_str)
        .or_else(|| message.get("error").and_then(Value::as_str))
        .map(ToOwned::to_owned)
        .or_else(|| {
            message
                .get("error")
                .filter(|value| !value.is_null())
                .and_then(|value| serde_json::to_string(value).ok())
        })
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "Pi rejected the prompt".into());
    provider.event(
        EventKind::TurnCompleted,
        json!({ "state": "failed", "errorMessage": error_message }),
        &RequestId::String("pi-prompt".into()),
        "response",
        message,
    )
}

/// Pi ending its stream. With nothing in flight (`idle`) the exit is orderly
/// and the session ends as stopped; otherwise it is an error.
pub(crate) fn session_exited<T: JsonTransport>(
    provider: &PiProvider<T>,
    idle: bool,
) -> ProviderEvent {
    let thread_id = provider
        .session
        .as_ref()
        .map(|session| session.thread_id.clone())
        .unwrap_or_else(|| "pi-pending-thread".into());
    ProviderEvent::new(
        provider.kind(),
        provider.config.instance_id.clone(),
        thread_id,
        EventKind::SessionExited,
        if idle {
            json!({
                "reason": "Pi process exited while idle",
                "recoverable": true,
                "exitKind": "orderly"
            })
        } else {
            json!({
                "reason": "Pi process exited",
                "recoverable": false,
                "exitKind": "error"
            })
        },
        Some(RawEvent {
            source: "pi.rpc".into(),
            method: Some("eof".into()),
            message_type: Some("session_exit".into()),
            payload: Value::Null,
        }),
    )
}

impl<T: JsonTransport> PiProvider<T> {
    /// Nothing in flight: a session with no turn, call, open request,
    /// compaction or settled turn still to report.
    pub(crate) fn idle(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|session| session.active_turn_id.is_none())
            && self.pending_calls.is_empty()
            && self.pending_ui.is_empty()
            && !self.compact_pending
            && self.settle_message.is_none()
            && self.prompt_failure.is_none()
    }
}
