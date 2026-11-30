//! The whole state of each root tool call, so every `tool_call_update`
//! reaches the chat as the call it updates. The runtime replaces an item's
//! data with each update, and ACP updates carry only what changed: without
//! this a status-only update would drop the call's kind, input and content.
//! A field set to null clears it (ACP v2, T3 Code `ed5afae179`; ACP v1
//! reads a null `name` as unchanged), and a sent field replaces the old one,
//! so a content replacement replaces streamed content (`15cf8b122c`). A
//! `tool_call_content_chunk` extends the call's content list, text onto its
//! last text block, so a later replacement still replaces all of it.

use crate::mapping_values::content_text;
use crate::AcpProvider;
use agent_client_protocol::{AcpIncoming, AcpProtocolGeneration};
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::ProviderSession;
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
    /// `v1` keeps the call's name when the update sends a null one. A
    /// finished call is kept, so an output chunk after it still extends it.
    pub(crate) fn merge(&mut self, session: &str, update: &Value, v1: bool) -> Option<Value> {
        let update = update.as_object()?;
        let id = update.get("toolCallId")?.as_str()?.to_owned();
        let mut state = self.take(session, &id);
        for (key, value) in update {
            if value.is_null() {
                if !(v1 && key == "name") {
                    state.remove(key);
                }
            } else {
                state.insert(key.clone(), value.clone());
            }
        }
        Some(self.keep(id, state))
    }

    /// Adds a `tool_call_content_chunk` to its call and returns the merged
    /// call as a `tool_call_update`; `None` for a chunk with nothing to show.
    pub(crate) fn chunk(&mut self, session: &str, update: &Value) -> Option<Value> {
        let id = update.get("toolCallId")?.as_str()?.to_owned();
        let block = update.get("content")?;
        let text = match block.get("type").and_then(Value::as_str) {
            Some("content") => {
                let text = content_text(block.get("content"));
                if text.is_empty() {
                    return None;
                }
                Some(text)
            }
            Some("diff") => None,
            _ => return None,
        };
        let mut state = self.take(session, &id);
        state.insert("toolCallId".into(), Value::String(id.clone()));
        state
            .entry("status")
            .or_insert_with(|| "in_progress".into());
        let content = state
            .entry("content")
            .or_insert_with(|| Value::Array(Vec::new()));
        if !content.is_array() {
            *content = Value::Array(Vec::new());
        }
        let list = content.as_array_mut().expect("content list");
        match text {
            Some(text) => append_text(list, &text),
            None => list.push(block.clone()),
        }
        state.insert("sessionUpdate".into(), "tool_call_update".into());
        Some(self.keep(id, state))
    }

    fn take(&mut self, session: &str, id: &str) -> Map<String, Value> {
        if self.session.as_deref() != Some(session) {
            self.calls.clear();
            self.session = Some(session.to_owned());
        }
        let position = self.calls.iter().position(|(tracked, _)| tracked == id);
        position
            .and_then(|position| self.calls.remove(position))
            .map(|(_, state)| state)
            .unwrap_or_default()
    }

    fn keep(&mut self, id: String, state: Map<String, Value>) -> Value {
        let merged = Value::Object(state.clone());
        if self.calls.len() >= MERGED_CALL_LIMIT {
            self.calls.pop_front();
        }
        self.calls.push_back((id, state));
        merged
    }
}

/// Extends the last text block of a content list, or adds one.
fn append_text(list: &mut Vec<Value>, text: &str) {
    let last_text = list.last_mut().filter(|last| {
        last.get("type").and_then(Value::as_str) == Some("content")
            && last.pointer("/content/type").and_then(Value::as_str) == Some("text")
    });
    if let Some(Value::String(existing)) =
        last_text.and_then(|last| last.pointer_mut("/content/text"))
    {
        existing.push_str(text);
        return;
    }
    list.push(serde_json::json!({"type": "content", "content": {"type": "text", "text": text}}));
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
        let v1 = self.protocol_generation() == AcpProtocolGeneration::V1;
        let merged = match update.get("sessionUpdate").and_then(Value::as_str) {
            Some("tool_call" | "tool_call_update") => self.tool_call_states.merge(root, update, v1),
            Some("tool_call_content_chunk") => self.tool_call_states.chunk(root, update),
            _ => return,
        };
        if let Some(merged) = merged {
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
            false,
        );
        let merged = states
            .merge("s", &json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"in_progress","title":null,"content":[{"type":"content","content":{"type":"text","text":"b"}}]}), false)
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
                false,
            )
            .unwrap();
        assert_eq!(done["kind"], "execute");
    }

    #[test]
    fn a_v1_null_name_keeps_the_name() {
        let mut states = ToolCallStates::default();
        let start = json!({"sessionUpdate":"tool_call","toolCallId":"t","name":"Bash"});
        states.merge("s", &start, true);
        let update = json!({"sessionUpdate":"tool_call_update","toolCallId":"t","name":null});
        assert_eq!(states.merge("s", &update, true).unwrap()["name"], "Bash");
        assert!(states
            .merge("s", &update, false)
            .unwrap()
            .get("name")
            .is_none());
    }

    #[test]
    fn chunks_extend_content_and_a_replacement_replaces_them() {
        let text = |value: &str| json!([{"type":"content","content":{"type":"text","text":value}}]);
        let chunk = |value: &str| json!({"sessionUpdate":"tool_call_content_chunk","toolCallId":"t","content":{"type":"content","content":{"type":"text","text":value}}});
        let mut states = ToolCallStates::default();
        let update = |status: &str, value: &str| json!({"sessionUpdate":"tool_call_update","toolCallId":"t","title":"Stream","status":status,"content":text(value)});
        states.merge("s", &update("in_progress", "one"), false);
        let streamed = states.chunk("s", &chunk("two")).unwrap();
        assert_eq!(streamed["content"], text("onetwo"));
        assert_eq!(streamed["sessionUpdate"], "tool_call_update");
        assert_eq!(streamed["title"], "Stream");
        let replaced = states
            .merge("s", &update("completed", "replacement"), false)
            .unwrap();
        assert_eq!(replaced["content"], text("replacement"));
        let more = states.chunk("s", &chunk("-more")).unwrap();
        assert_eq!(more["content"], text("replacement-more"));
        assert_eq!(more["status"], "completed");
        let diff = json!({"type":"diff","changes":[{"operation":"add","path":"/a.txt"}],"patch":{"format":"git_patch","text":"PATCH"}});
        let with_diff = states
            .chunk(
                "s",
                &json!({"sessionUpdate":"tool_call_content_chunk","toolCallId":"t","content":diff}),
            )
            .unwrap();
        assert_eq!(with_diff["content"][1], diff);
        let empty = json!({"sessionUpdate":"tool_call_content_chunk","toolCallId":"t","content":{"type":"content","content":{"type":"image"}}});
        assert!(states.chunk("s", &empty).is_none());
    }
}
