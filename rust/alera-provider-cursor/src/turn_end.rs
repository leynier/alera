//! How a Cursor run's terminal frame ends the turn.

use super::CursorProvider;
use alera_provider_protocol::{EventKind, ProviderError, ProviderEvent, TurnStatus};
use cursor_agent_sdk::RunStreamMessage;
use serde_json::Value;

/// After a turn ends, a retryable stream error can make Cursor's SDK resume
/// the run from an older checkpoint. When those resumes save nothing, or its
/// connection retries run out, it ends the run with one of these errors
/// although the answer was already delivered.
const POST_TURN_RETRY_ERRORS: [&str; 2] = [
    "Agent turn stopped after repeated resume attempts made no progress",
    "Connection failed repeatedly",
];

impl CursorProvider {
    /// Tracks whether the agent's latest turn ended with no new work since.
    pub(super) fn track_turn_end(&mut self, message: &RunStreamMessage) {
        let Some(update) = message.interaction_update.as_ref() else {
            return;
        };
        match update.get("type").and_then(Value::as_str) {
            Some("turn-ended") => {
                self.turn_ended = true;
                let usage = update
                    .get("usage")
                    .or_else(|| update.get("update").and_then(|value| value.get("usage")));
                if let Some(usage) = usage.and_then(TurnUsage::read) {
                    self.turn_usage = Some(match self.turn_usage.take() {
                        Some(total) => total.add(usage),
                        None => usage,
                    });
                }
            }
            Some(
                "step-started"
                | "user-message-appended"
                | "text-delta"
                | "thinking-delta"
                | "partial-tool-call"
                | "tool-call-started",
            ) => self.turn_ended = false,
            _ => {}
        }
    }

    /// Completes a run's terminal events. The last failed status names a
    /// failure the result left blank, and a resume that failed after the turn
    /// already ended does not fail it.
    pub(super) fn settle_terminal_events(
        &self,
        events: &mut Vec<ProviderEvent>,
    ) -> Result<(), ProviderError> {
        if let Some(usage) = &self.turn_usage {
            for event in events.iter_mut() {
                if event.kind == EventKind::TurnCompleted
                    && event.payload.get("tokenUsage").is_none()
                {
                    let complete = event.payload["state"] == "completed";
                    event.payload["tokenUsage"] = usage.payload(complete);
                }
            }
        }
        if let Some(message) = self.last_status_error_message.as_deref() {
            for event in events.iter_mut() {
                if event.kind == EventKind::TurnCompleted
                    && message_type(event) == Some("result")
                    && event.payload.get("errorMessage").is_none()
                {
                    event.payload["errorMessage"] = Value::String(message.to_owned());
                    event.validate()?;
                }
            }
        }
        if !self.turn_ended {
            return Ok(());
        }
        let mut settled = false;
        for event in events.iter_mut() {
            match event.kind {
                EventKind::RuntimeError if is_late_resume(event.payload.get("message")) => {
                    event.kind = EventKind::ThreadStateChanged;
                }
                EventKind::TurnCompleted
                    if event.payload["state"] == "failed"
                        && is_late_resume(event.payload.get("errorMessage")) =>
                {
                    event.payload["state"] = serde_json::json!(TurnStatus::Completed);
                    if let Some(payload) = event.payload.as_object_mut() {
                        for key in ["errorMessage", "errorCode", "failureClass"] {
                            payload.remove(key);
                        }
                    }
                    event.validate()?;
                    settled = true;
                }
                _ => {}
            }
        }
        if settled {
            // Text from a resume that made no progress is not the turn's answer.
            events.retain(|event| {
                event.kind != EventKind::ContentDelta || message_type(event) != Some("result")
            });
        }
        Ok(())
    }
}

fn message_type(event: &ProviderEvent) -> Option<&str> {
    event.raw.as_ref()?.message_type.as_deref()
}

fn is_late_resume(message: Option<&Value>) -> bool {
    message
        .and_then(Value::as_str)
        .is_some_and(|message| POST_TURN_RETRY_ERRORS.contains(&message))
}

/// A turn-ended update's billed tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TurnUsage {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    reasoning: Option<u64>,
}

impl TurnUsage {
    fn read(usage: &Value) -> Option<Self> {
        let count = |key: &str| usage.get(key).and_then(Value::as_u64);
        Some(Self {
            input: count("inputTokens")?,
            output: count("outputTokens")?,
            cache_read: count("cacheReadTokens").unwrap_or(0),
            cache_write: count("cacheWriteTokens").unwrap_or(0),
            reasoning: count("reasoningTokens"),
        })
    }

    fn add(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_read: self.cache_read + other.cache_read,
            cache_write: self.cache_write + other.cache_write,
            reasoning: match (self.reasoning, other.reasoning) {
                (None, None) => None,
                (left, right) => Some(left.unwrap_or(0) + right.unwrap_or(0)),
            },
        }
    }

    /// Cursor's input tokens already include cache reads and writes.
    fn payload(&self, complete: bool) -> Value {
        let mut payload = serde_json::json!({
            "usageScope": "main_agent",
            "usageStatus": if complete { "complete" } else { "partial" },
            "hasSubagents": false,
            "inputTokens": self.input,
            "cachedInputTokens": self.cache_read,
            "cacheCreationTokens": self.cache_write,
            "outputTokens": self.output,
        });
        if let Some(reasoning) = self.reasoning {
            payload["reasoningTokens"] = serde_json::json!(reasoning);
        }
        payload
    }
}
