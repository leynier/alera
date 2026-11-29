//! A sub-agent's transcript drained into chat items under the call that
//! launched it, after T3 Code's `drainSubagentTranscript`: each read
//! re-projects the children's transcript tails, and only entries that are
//! new or changed become item events. A final read settles what still runs,
//! including entries that scrolled out of the tail.

use crate::child_records::{find_record, Launch};
use crate::child_transcript::{
    project, read_tail, Dated, Entry, BATCH_TRANSCRIPT_BYTES, TRANSCRIPT_BYTE_CAP,
};
use alera_provider_protocol::{EventKind, ProviderEvent, ProviderKind};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

/// Items followed per sub-agent; entries past it are not shown.
const MAX_ITEMS: usize = 4_096;

/// What a sub-agent's call asked, and what its drains showed so far.
#[derive(Debug, Default)]
pub(crate) struct Drain {
    /// Each shown item's last payload and whether it still runs.
    shown: HashMap<String, (Value, bool)>,
    /// Whether each child's latest entry is a reply.
    last_is_reply: HashMap<String, bool>,
    /// The children the records proved.
    pub(crate) children: Vec<String>,
    /// The latest reply, as the task's result.
    pub(crate) answer: Option<String>,
}

/// Where the events of one sub-agent go.
pub(crate) struct Target<'a> {
    pub(crate) provider: &'a ProviderKind,
    pub(crate) instance: &'a str,
    pub(crate) thread: &'a str,
    pub(crate) turn: Option<&'a str>,
    pub(crate) call: &'a str,
}

impl Target<'_> {
    pub(crate) fn event(&self, kind: EventKind, payload: Value) -> ProviderEvent {
        let mut event = ProviderEvent::new(
            self.provider.clone(),
            self.instance.to_owned(),
            self.thread.to_owned(),
            kind,
            payload,
            None,
        );
        event.turn_id = self.turn.map(str::to_owned);
        event
    }
}

/// `(payload, still running)` of an entry's chat item.
fn item_payload(entry: &Entry) -> (Value, bool) {
    match entry {
        Entry::Tool { update, .. } => {
            let payload = alera_provider_acp::tool_item_payload(update);
            let open = !matches!(
                update.get("status").and_then(Value::as_str),
                Some("completed" | "failed")
            );
            (payload, open)
        }
        Entry::Reasoning {
            title,
            text,
            running: true,
            ..
        } => (
            json!({"itemType": "reasoning", "status": "inProgress", "title": title, "data": {"text": text}}),
            true,
        ),
        Entry::Reasoning { title, text, .. } => (
            json!({"itemType": "reasoning", "status": "completed", "title": title, "data": {"text": text}}),
            false,
        ),
        Entry::Assistant { text, .. } => (
            json!({"itemType": "assistant_message", "status": "completed", "data": {"text": text}}),
            false,
        ),
        Entry::User { text, .. } => (
            json!({"itemType": "user_message", "status": "completed", "data": {"text": text}}),
            false,
        ),
        Entry::Error { message, .. } => (
            json!({"itemType": "error", "status": "completed", "title": message, "data": {"message": message}}),
            false,
        ),
    }
}

/// Orders a batch's entries by time; an undated entry keeps its child's
/// previous time so the order stays total.
fn interleave(per_child: Vec<Vec<Dated>>) -> Vec<Entry> {
    let mut keyed: Vec<(i64, usize, Entry)> = Vec::new();
    for entries in per_child {
        let mut last = 0;
        for dated in entries {
            if let Some(ms) = dated
                .created_at
                .as_deref()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map(|at| at.timestamp_millis())
            {
                last = ms;
            }
            let position = keyed.len();
            keyed.push((last, position, dated.entry));
        }
    }
    keyed.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)));
    keyed.into_iter().map(|(_, _, entry)| entry).collect()
}

impl Drain {
    /// Every child ends on a reply, so no closing reply is still to come.
    pub(crate) fn replies_settled(&self) -> bool {
        !self.last_is_reply.is_empty() && self.last_is_reply.values().all(|reply| *reply)
    }

    /// Reads the children's transcripts and returns the item events of what
    /// changed. `finalize` settles what still runs.
    pub(crate) fn read(
        &mut self,
        root: &Path,
        session: &str,
        child_session: Option<&str>,
        launch: &Launch,
        target: &Target<'_>,
        finalize: bool,
    ) -> Vec<ProviderEvent> {
        let Some(record) = find_record(root, session, target.call, child_session, launch) else {
            return self.settle_open(target, finalize, &[]);
        };
        self.children = record.children.iter().map(|(id, _)| id.clone()).collect();
        let count = record.children.len() as u64;
        let cap = TRANSCRIPT_BYTE_CAP.min(BATCH_TRANSCRIPT_BYTES / count.max(1));
        let batch = record.children.len() > 1;
        let mut per_child = Vec::new();
        for (child, child_launch) in &record.children {
            let Some((contents, _)) = read_tail(root, child, cap) else {
                continue;
            };
            let label = batch.then_some(if child_launch.role.is_empty() {
                child.as_str()
            } else {
                child_launch.role.as_str()
            });
            // Prefixed even alone, so ids hold when a sibling appears.
            let entries = project(
                &contents,
                &child_launch.prompt,
                &format!("{child}:"),
                label,
                finalize,
            );
            if let Some(last) = entries.last() {
                let reply = matches!(last.entry, Entry::Assistant { .. });
                self.last_is_reply.insert(child.clone(), reply);
            }
            per_child.push(entries);
        }
        let entries = if batch {
            interleave(per_child)
        } else {
            per_child
                .into_iter()
                .flatten()
                .map(|dated| dated.entry)
                .collect()
        };
        let mut events = Vec::new();
        let ids: Vec<String> = entries.iter().map(|entry| entry.id().to_owned()).collect();
        for entry in &entries {
            if let Entry::Assistant { text, .. } = entry {
                self.answer = Some(text.clone());
            }
            let child = entry.id().split(':').next().unwrap_or_default();
            if let Some(event) = self.show(entry.id(), child, item_payload(entry), target) {
                events.push(event);
            }
        }
        events.extend(self.settle_open(target, finalize, &ids));
        events
    }

    /// The event for an item whose payload changed since it was last shown.
    fn show(
        &mut self,
        id: &str,
        child: &str,
        (mut payload, open): (Value, bool),
        target: &Target<'_>,
    ) -> Option<ProviderEvent> {
        payload["parentToolUseId"] = Value::String(target.call.to_owned());
        payload["subagentThreadId"] = Value::String(child.to_owned());
        let seen = self.shown.get(id);
        if seen.is_some_and(|(shown, _)| *shown == payload) {
            return None;
        }
        if seen.is_none() && self.shown.len() >= MAX_ITEMS {
            return None;
        }
        let kind = match (open, seen.is_some()) {
            (false, _) => EventKind::ItemCompleted,
            (true, false) => EventKind::ItemStarted,
            (true, true) => EventKind::ItemUpdated,
        };
        self.shown.insert(id.to_owned(), (payload.clone(), open));
        let mut event = target.event(kind, payload);
        event.item_id = Some(id.to_owned());
        Some(event)
    }

    /// On a final read, ends the items still shown as running that this
    /// read did not settle: a tool as interrupted, thinking as done.
    fn settle_open(
        &mut self,
        target: &Target<'_>,
        finalize: bool,
        read: &[String],
    ) -> Vec<ProviderEvent> {
        if !finalize {
            return Vec::new();
        }
        let open: Vec<(String, Value)> = self
            .shown
            .iter()
            .filter(|(id, (_, open))| *open && !read.contains(id))
            .map(|(id, (payload, _))| (id.clone(), payload.clone()))
            .collect();
        let mut events = Vec::new();
        for (id, mut payload) in open {
            let reasoning = payload.get("itemType").and_then(Value::as_str) == Some("reasoning");
            payload["status"] = json!(if reasoning { "completed" } else { "failed" });
            self.shown.insert(id.clone(), (payload.clone(), false));
            let mut event = target.event(EventKind::ItemCompleted, payload);
            event.item_id = Some(id);
            events.push(event);
        }
        events
    }
}
