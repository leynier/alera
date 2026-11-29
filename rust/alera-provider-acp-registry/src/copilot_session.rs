//! A Copilot session that is gone or locked, after T3 Code `28bfae00d4`.
//! Copilot then fails every prompt until its process is replaced, so a
//! prompt that fails this way ends its turn asking the host for a new
//! process, which resumes the session on the next message. A resume that
//! fails this way reads as a conversation that cannot be resumed, so the
//! host starts a new Copilot session with the chat's history, as it does
//! for Claude Code's lost conversations.

use alera_provider_protocol::{EventKind, ProviderError, ProviderEvent, TurnStatus};
use serde_json::{json, Value};

/// JSON-RPC internal error, which Copilot answers a broken session with.
const INTERNAL_ERROR: i64 = -32603;
/// ACP's resource-not-found error for a session it does not know.
const RESOURCE_NOT_FOUND: i64 = -32002;
const LOST_SESSION_MARKERS: &[&str] = &[
    "session event delivery failed: session not found: ",
    "session lock unavailable during is_session_generation_current: acquisition timed out",
];
/// Resume failures that name the session as missing or locked.
const RESUME_LOST_MARKERS: &[&str] = &["session not found", "session lock unavailable"];

pub(crate) const RESUME_LOST_MESSAGE: &str = "Copilot could not find or lock this session to resume. Send the message again to continue in a new Copilot session with this chat's history.";

/// Older Copilot reports the cause in `data.details`, its native ACP layer
/// (1.0.105) in the message.
fn texts<'a>(message: Option<&'a str>, data: Option<&'a Value>) -> [Option<&'a str>; 2] {
    [
        message,
        data.and_then(|data| data.get("details"))
            .and_then(Value::as_str),
    ]
}

fn names_any(message: Option<&str>, data: Option<&Value>, markers: &[&str]) -> bool {
    texts(message, data)
        .into_iter()
        .flatten()
        .any(|text| markers.iter().any(|marker| text.contains(marker)))
}

/// Marks a prompt's failed turn whose error says the session is lost or
/// locked, so the host replaces the process before the next turn.
pub(crate) fn mark_lost_session_turn(event: &mut ProviderEvent) {
    if event.kind != EventKind::TurnCompleted
        || event.payload.get("state") != Some(&json!(TurnStatus::Failed))
    {
        return;
    }
    let code = event.payload.pointer("/error/code").and_then(Value::as_i64);
    let lost = code == Some(INTERNAL_ERROR)
        && names_any(
            event.payload.get("errorMessage").and_then(Value::as_str),
            event.payload.pointer("/error/data"),
            LOST_SESSION_MARKERS,
        );
    if lost {
        event.payload["restartProvider"] = Value::Bool(true);
    }
}

/// The error a failed resume of a lost or locked session surfaces as.
pub(crate) fn resume_error(error: ProviderError) -> ProviderError {
    match &error {
        ProviderError::Rpc {
            code,
            message,
            data,
        } if *code == RESOURCE_NOT_FOUND
            || names_any(Some(message), data.as_ref(), RESUME_LOST_MARKERS) =>
        {
            ProviderError::InvalidState(RESUME_LOST_MESSAGE.into())
        }
        _ => error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_provider_protocol::ProviderKind;

    fn failed(error: Value) -> ProviderEvent {
        let mut payload =
            json!({"state": "failed", "error": {"code": error["code"], "data": error.get("data")}});
        payload["errorMessage"] = error["message"].clone();
        ProviderEvent::new(
            ProviderKind::Other("acpRegistry".into()),
            "copilot",
            "thread",
            EventKind::TurnCompleted,
            payload,
            None,
        )
    }

    #[test]
    fn lost_and_locked_sessions_restart_and_other_errors_do_not() {
        let cases = [
            (
                json!({"code":-32603,"message":"Internal error","data":{"details":"Request session.send failed with message: session event delivery failed: session not found: copilot-session"}}),
                true,
            ),
            (
                json!({"code":-32603,"message":"Request session.send failed with message: session event delivery failed: session not found: copilot-session"}),
                true,
            ),
            (
                json!({"code":-32603,"message":"Internal error","data":{"details":"session lock unavailable during is_session_generation_current: acquisition timed out"}}),
                true,
            ),
            (
                json!({"code":-32603,"message":"Request session.send failed with message: session lock unavailable during is_session_generation_current: acquisition timed out"}),
                true,
            ),
            (
                json!({"code":-32603,"message":"Request session.send failed with message: Session directory no longer exists"}),
                false,
            ),
            (
                json!({"code":-32000,"message":"session event delivery failed: session not found: x"}),
                false,
            ),
        ];
        for (error, restarts) in cases {
            let mut event = failed(error);
            mark_lost_session_turn(&mut event);
            assert_eq!(event.restarts_provider(), restarts, "{}", event.payload);
        }
    }

    #[test]
    fn a_lost_resume_reads_as_not_resumable() {
        let lost = resume_error(ProviderError::Rpc {
            code: -32603,
            message: "Internal error".into(),
            data: Some(json!({"details":"session not found: abc"})),
        });
        assert!(
            matches!(lost, ProviderError::InvalidState(message) if message == RESUME_LOST_MESSAGE)
        );
        let other = resume_error(ProviderError::Rpc {
            code: -32603,
            message: "Internal error".into(),
            data: None,
        });
        assert!(matches!(other, ProviderError::Rpc { .. }));
    }
}
