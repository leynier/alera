//! Muse's `turn/retryScheduled` and `turn/modelRetryScheduled`, as T3 Code
//! 7da0ef0e1f shows them: a live `error` item titled "Provider retry" while
//! Muse waits, one per retry chain. Muse sends no recovered event, so model
//! output, token usage or the turn's end settles the open rows.

use crate::event_mapping::event;
use alera_provider_protocol::{EventKind, ProviderEvent, RawEvent};
use muse_agent_sdk::MuseFrame;
use serde_json::{json, Value};

/// Item kinds only the model produces; reminder children and other runtime
/// items can start while the model is still retrying.
const MODEL_OUTPUT_KINDS: [&str; 3] = ["agentMessage", "reasoning", "toolCall"];

#[derive(Debug)]
struct RetryRow {
    method: String,
    item_id: String,
    turn_id: Option<String>,
    data: Value,
    running: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Retries(Vec<RetryRow>);

impl Retries {
    /// The retry item [frame] opens or updates, if it schedules a retry.
    pub(crate) fn scheduled(
        &mut self,
        frame: &MuseFrame,
        instance: &str,
        thread: &str,
        active_turn: Option<&str>,
    ) -> Option<ProviderEvent> {
        let MuseFrame::Notification {
            method,
            params,
            raw,
        } = frame
        else {
            return None;
        };
        if !matches!(
            method.as_str(),
            "turn/retryScheduled" | "turn/modelRetryScheduled"
        ) {
            return None;
        }
        let number = |key: &str| params.get(key).and_then(Value::as_u64);
        let attempt = number("attempt").unwrap_or(1);
        let cause = params
            .get("httpStatus")
            .and_then(Value::as_u64)
            .map(|status| format!("HTTP {status}"))
            .or_else(|| {
                params
                    .get("errorKind")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            });
        let reason = params
            .get("reason")
            .and_then(Value::as_str)
            .filter(|reason| !reason.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| match &cause {
                Some(cause) => format!("Model request failed ({cause})"),
                None => "Model request failed".into(),
            });
        let delay = params
            .get("retryDelayMs")
            .and_then(Value::as_f64)
            .map(|delay| delay.max(0.0) as u64);
        let turn_id = params
            .get("turnId")
            .and_then(Value::as_str)
            .or(active_turn)
            .map(str::to_owned);
        // A chain's first retry opens a row; its later attempts update it.
        let existing = (attempt > 1)
            .then(|| self.0.iter().rposition(|row| &row.method == method))
            .flatten();
        let item_id = match existing {
            Some(index) => self.0[index].item_id.clone(),
            None => {
                let source = params
                    .pointer("/sourceRange/first/id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        format!("{}:{}", turn_id.as_deref().unwrap_or(""), self.0.len())
                    });
                format!("retry:{source}")
            }
        };
        // Muse counts the first request as attempt 1; retries count from it.
        let data = json!({
            "attempt": attempt,
            "maxAttempts": number("maxAttempts").map(|max| max.saturating_sub(1).max(1)),
            "retryDelayMs": delay,
            "errorStatus": params.get("httpStatus"),
            "error": reason,
            "code": params.get("errorKind"),
        });
        let mut detail = format!("{reason}.");
        if let Some(delay) = delay {
            detail.push_str(&format!(" Retrying in {}s.", delay.div_ceil(1000)));
        }
        let row = RetryRow {
            method: method.clone(),
            item_id,
            turn_id,
            data,
            running: true,
        };
        let kind = if existing.is_some() {
            EventKind::ItemUpdated
        } else {
            EventKind::ItemStarted
        };
        let raw = RawEvent {
            source: crate::events::SOURCE.into(),
            method: Some(method.clone()),
            message_type: Some(method.clone()),
            payload: raw.clone(),
        };
        let event = row.event(instance, thread, kind, "Provider retry", &detail, raw);
        match existing {
            Some(index) => self.0[index] = row,
            None => self.0.push(row),
        }
        Some(event)
    }

    /// The rows [frame] settles: model output or usage means the request
    /// went through, and the turn's end closes whatever is open.
    pub(crate) fn settled_by(
        &mut self,
        frame: &MuseFrame,
        instance: &str,
        thread: &str,
    ) -> Vec<ProviderEvent> {
        let MuseFrame::Notification { method, params, .. } = frame else {
            return Vec::new();
        };
        let recovered = match method.as_str() {
            "item/started" => params
                .pointer("/item/kind")
                .and_then(Value::as_str)
                .is_some_and(|kind| MODEL_OUTPUT_KINDS.contains(&kind)),
            "session/tokenUsage" => true,
            "turn/completed" => params.get("terminal").and_then(Value::as_str) == Some("completed"),
            _ => return Vec::new(),
        };
        if !recovered && method != "turn/completed" {
            return Vec::new();
        }
        let ended = method == "turn/completed";
        let (status, title, detail) = if recovered {
            ("completed", "Provider recovered", "Muse recovered.")
        } else {
            ("failed", "Provider retry stopped", "Muse stopped retrying.")
        };
        let events = self
            .0
            .iter_mut()
            .filter(|row| row.running)
            .map(|row| {
                row.running = false;
                let raw = RawEvent {
                    source: crate::events::SOURCE.into(),
                    method: Some(method.clone()),
                    message_type: Some("retry_settled".into()),
                    payload: Value::Null,
                };
                let mut event = row.event(
                    instance,
                    thread,
                    EventKind::ItemCompleted,
                    title,
                    detail,
                    raw,
                );
                event.payload["status"] = json!(status);
                event
            })
            .collect();
        if ended {
            self.0.clear();
        }
        events
    }
}

impl RetryRow {
    fn event(
        &self,
        instance: &str,
        thread: &str,
        kind: EventKind,
        title: &str,
        detail: &str,
        raw: RawEvent,
    ) -> ProviderEvent {
        let retrying = kind != EventKind::ItemCompleted;
        let payload = json!({
            "itemType": "error",
            "status": if retrying { "inProgress" } else { "completed" },
            "title": title,
            "detail": detail,
            "data": self.data,
            "providerRetry": retrying,
        });
        event(
            instance,
            thread,
            kind,
            payload,
            raw,
            self.turn_id.clone(),
            Some(self.item_id.clone()),
        )
    }
}
