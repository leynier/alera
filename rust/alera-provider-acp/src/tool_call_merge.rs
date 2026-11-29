//! The whole state of each root tool call, so every `tool_call_update`
//! reaches the chat as the call it updates. The runtime replaces an item's
//! data with each update, and ACP updates carry only what changed: without
//! this a status-only update would drop the call's kind, input and content.
//! A field set to null clears it (ACP v2, T3 Code `ed5afae179`), and a sent
//! field replaces the old one, so a content replacement replaces streamed
//! content (`15cf8b122c`).

use crate::mapping_values::tool_status;
use crate::AcpProvider;
use agent_client_protocol::AcpIncoming;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{ItemStatus, ProviderSession};
use serde_json::{Map, Value};
use std::collections::VecDeque;

const MERGED_CALL_LIMIT: usize = 256;

#[derive(Debug, Default)]
pub(crate) struct ToolCallStates {
    session: Option<String>,
    calls: VecDeque<(String, Map<String, Value>)>,
}

impl ToolCallStates {
    pub(crate) fn reset(&mut self) {
        self.session = None;
        self.calls.clear();
    }

    /// Merges `update` into its call's state and returns the merged call.
    /// A terminal status forgets the call once it is merged.
    pub(crate) fn merge(&mut self, session: &str, update: &Value) -> Option<Value> {
        let update = update.as_object()?;
        let id = update.get("toolCallId")?.as_str()?.to_owned();
        if self.session.as_deref() != Some(session) {
            self.calls.clear();
            self.session = Some(session.to_owned());
        }
        let position = self.calls.iter().position(|(tracked, _)| *tracked == id);
        let mut state = match position {
            Some(position) => self.calls.remove(position).map(|(_, state)| state),
            None => None,
        }
        .unwrap_or_default();
        for (key, value) in update {
            if value.is_null() {
                state.remove(key);
            } else {
                state.insert(key.clone(), value.clone());
            }
        }
        let merged = Value::Object(state.clone());
        let terminal = matches!(
            tool_status(&merged),
            Some(ItemStatus::Completed | ItemStatus::Failed | ItemStatus::Declined)
        );
        if !terminal {
            if self.calls.len() >= MERGED_CALL_LIMIT {
                self.calls.pop_front();
            }
            self.calls.push_back((id, state));
        }
        Some(merged)
    }
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Replaces a root tool call update with the merged call.
    pub(crate) fn merge_tool_calls(
        &mut self,
        incoming: &mut AcpIncoming,
        session: &ProviderSession,
    ) {
        let AcpIncoming::Notification { params, .. } = incoming else {
            return;
        };
        let root = session.native_thread_id.as_str();
        if params.get("sessionId").and_then(Value::as_str) != Some(root) {
            return;
        }
        let Some(update) = params.get_mut("update") else {
            return;
        };
        if !matches!(
            update.get("sessionUpdate").and_then(Value::as_str),
            Some("tool_call" | "tool_call_update")
        ) {
            return;
        }
        if let Some(merged) = self.tool_call_states.merge(root, update) {
            *update = merged;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ToolCallStates;
    use serde_json::json;

    #[test]
    fn updates_keep_absent_fields_clear_nulls_and_replace_sent_ones() {
        let mut states = ToolCallStates::default();
        states.merge(
            "s",
            &json!({"sessionUpdate":"tool_call","toolCallId":"t","kind":"execute","title":"ls","rawInput":{"command":"ls"},"content":[{"type":"content","content":{"type":"text","text":"a"}}],"status":"pending"}),
        );
        let merged = states
            .merge("s", &json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"in_progress","title":null,"content":[{"type":"content","content":{"type":"text","text":"b"}}]}))
            .unwrap();
        assert_eq!(merged["kind"], "execute");
        assert_eq!(merged["rawInput"], json!({"command":"ls"}));
        assert!(merged.get("title").is_none());
        assert_eq!(merged["content"][0]["content"]["text"], "b");
        assert_eq!(merged["sessionUpdate"], "tool_call_update");
        let done = states
            .merge(
                "s",
                &json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}),
            )
            .unwrap();
        assert_eq!(done["kind"], "execute");
        assert!(states.calls.is_empty(), "a finished call is forgotten");
    }
}
