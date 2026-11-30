//! Notes the agent reads ahead of its next prompt about work that ended
//! without telling it (`alera_core::runtime::agent_chat_turn_notes`): what a
//! provider exit or a runtime restart cut off, and the delegated tasks a
//! person's Stop stopped. They wait in the header until a turn that is not a
//! slash command carries them.

use alera_core::runtime::{
    lost_background_work_note, push_turn_note, turn_notes, AgentChatLostWork,
    AgentChatLostWorkCause, AGENT_CHAT_TURN_NOTES_KEY,
};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::session::ChatSession;

/// Whether the provider parses a command (`/name`) or a skill mention
/// (`$name`) from the start of `text`.
fn starts_with_command(text: &str) -> bool {
    let text = text.trim_start();
    text.starts_with('/')
        || text
            .strip_prefix('$')
            .and_then(|rest| rest.chars().next())
            .is_some_and(char::is_alphanumeric)
}

/// `text` after a line that says which agent sent it, when another chat's
/// agent did, so the agent does not take it for its user's. A prompt that
/// starts with a command or skill mention stays as sent.
pub(super) fn with_sender_line(origin: Option<&Value>, text: &str) -> String {
    let sender = origin
        .filter(|origin| origin["kind"] == "chatMessage")
        .and_then(|origin| origin["senderChatId"].as_str());
    match sender {
        Some(sender) if !starts_with_command(text) => {
            let note = format!(
                "[Alera: the agent in Alera chat {} sent this message, not the user.]",
                json!(sender)
            );
            if text.is_empty() {
                note
            } else {
                format!("{note}\n\n{text}")
            }
        }
        _ => text.to_owned(),
    }
}

impl ChatSession {
    /// Keeps `note` for the next turn.
    pub(super) fn add_turn_note(&mut self, note: String) {
        push_turn_note(&mut self.header.extra, note);
        self.pending.session();
    }

    /// `ChatOp::AddTurnNote`: keeps a host note for the next turn.
    pub(super) async fn receive_turn_note(&mut self, note: String) -> HostResult<Value> {
        if note.trim().is_empty() {
            return Err(HostError::format("note must not be empty"));
        }
        self.add_turn_note(note);
        self.flush()
            .await
            .map_err(|error| HostError::state(format!("The note could not be kept: {error}")))?;
        Ok(json!({"noted": true}))
    }

    /// The pending notes as one block for the head of the next prompt,
    /// cleared once taken. `None` when there are none.
    pub(super) fn take_turn_notes(&mut self) -> Option<String> {
        let notes = turn_notes(&self.header.extra);
        if notes.is_empty() {
            return None;
        }
        self.header.extra.remove(AGENT_CHAT_TURN_NOTES_KEY);
        self.pending.session();
        Some(format!("{}\n\n", notes.join("\n\n")))
    }

    /// The work this provider process still runs that its end cuts off:
    /// running native sub-agents and background work the agent waits on.
    pub(super) async fn lost_work_of_process(&mut self) -> Vec<AgentChatLostWork> {
        let mut lost = Vec::new();
        let mut named = Vec::new();
        for call_id in self.subagent_calls_of_process() {
            self.load_item(&call_id).await;
            let Some(subagent) = self
                .items
                .get(&call_id)
                .and_then(|call| call.normalized.get("subagent"))
                .filter(|subagent| subagent["status"] == "running")
            else {
                continue;
            };
            if let Some(task_id) = subagent["taskId"].as_str() {
                named.push(task_id.to_owned());
            }
            lost.push(AgentChatLostWork::subagent(
                subagent["description"].as_str(),
                subagent["taskId"].as_str(),
            ));
        }
        let mut awaited: Vec<(&String, bool)> = self
            .awaited_tasks
            .iter()
            .filter(|(task_id, _)| !named.contains(task_id))
            .map(|(task_id, task)| (task_id, task.subagent))
            .collect();
        awaited.sort();
        lost.extend(awaited.into_iter().map(|(task_id, subagent)| {
            if subagent {
                AgentChatLostWork::subagent(None, Some(task_id))
            } else {
                AgentChatLostWork::command(None, Some(task_id))
            }
        }));
        lost
    }

    /// Tells the next turn what the provider's exit cut off.
    pub(super) fn note_lost_work(&mut self, lost: &[AgentChatLostWork]) {
        if let Some(note) = lost_background_work_note(AgentChatLostWorkCause::ProviderExit, lost) {
            self.add_turn_note(note);
        }
    }
}
