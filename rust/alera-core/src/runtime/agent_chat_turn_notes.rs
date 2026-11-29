//! Notes the agent reads ahead of its next prompt, about work it started
//! that ended without telling it: a runtime restart or a provider exit that
//! killed its background work, or a person's Stop that stopped the tasks it
//! delegated (after T3 Code `RestartBackgroundNote`). They live in the chat
//! header under [AGENT_CHAT_TURN_NOTES_KEY] until a turn carries them.

use serde_json::{Map, Value};

/// Header key of the notes the next turn carries.
pub const AGENT_CHAT_TURN_NOTES_KEY: &str = "pendingTurnNotes";
/// The most notes a chat keeps; the oldest goes first.
const MAX_NOTES: usize = 8;
/// The most entries one note lists.
const MAX_NOTE_ENTRIES: usize = 10;
/// The most bytes one entry's label keeps.
const MAX_LABEL_BYTES: usize = 200;

/// What cut the work off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentChatLostWorkCause {
    RuntimeRestart,
    ProviderExit,
}

/// One piece of work a note names: its kind (`subagent`, `command`) and a
/// label that says which one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChatLostWork {
    pub kind: &'static str,
    pub label: String,
}

impl AgentChatLostWork {
    /// A sub-agent, named by its description and, when known, its task id.
    pub fn subagent(description: Option<&str>, task_id: Option<&str>) -> Self {
        Self {
            kind: "subagent",
            label: label_with_id(description, task_id, "sub-agent"),
        }
    }

    pub fn command(title: Option<&str>, task_id: Option<&str>) -> Self {
        Self {
            kind: "command",
            label: label_with_id(title, task_id, "background command"),
        }
    }
}

fn bounded(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default().trim();
    if line.len() <= MAX_LABEL_BYTES {
        return line.to_owned();
    }
    let mut end = MAX_LABEL_BYTES;
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &line[..end])
}

/// `<label> (id <id>)`, or whichever of the two is known.
pub fn label_with_id(label: Option<&str>, id: Option<&str>, fallback: &str) -> String {
    let label = label
        .map(bounded)
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| fallback.to_owned());
    match id.map(str::trim).filter(|id| !id.is_empty()) {
        Some(id) => format!("{label} (id {id})"),
        None => label,
    }
}

fn entries(lines: impl ExactSizeIterator<Item = String>) -> Vec<String> {
    let total = lines.len();
    let mut listed: Vec<String> = lines
        .take(MAX_NOTE_ENTRIES)
        .map(|line| format!("- {line}"))
        .collect();
    if total > MAX_NOTE_ENTRIES {
        listed.push(format!("- and {} more", total - MAX_NOTE_ENTRIES));
    }
    listed
}

/// The note for work a restart or a provider exit cut off. `None` when
/// nothing was cut off.
pub fn lost_background_work_note(
    cause: AgentChatLostWorkCause,
    work: &[AgentChatLostWork],
) -> Option<String> {
    if work.is_empty() {
        return None;
    }
    let what = match cause {
        AgentChatLostWorkCause::RuntimeRestart => "the Alera runtime restarted",
        AgentChatLostWorkCause::ProviderExit => "the agent's process exited",
    };
    let mut lines = vec![format!(
        "Note: {what}, and this background work was cancelled before it finished. It will not report back on its own, so start again what you still need and wait for its result:"
    )];
    lines.extend(entries(
        work.iter()
            .map(|entry| format!("{}: {}", entry.kind, entry.label)),
    ));
    Some(lines.join("\n"))
}

/// The note for delegated tasks a person's Stop of this chat stopped, each
/// named by its label. `None` when it stopped none.
pub fn stopped_delegated_tasks_note(labels: &[String]) -> Option<String> {
    if labels.is_empty() {
        return None;
    }
    let mut lines = vec![
        "Note: Stop on this chat also stopped these delegated tasks before they finished. They will not report back on their own, so check them with chat_task_status and start again what you still need:".to_owned(),
    ];
    lines.extend(entries(labels.iter().cloned()));
    Some(lines.join("\n"))
}

/// Adds `note` to the header's pending notes, once.
pub fn push_turn_note(extra: &mut Map<String, Value>, note: String) {
    let mut notes = turn_notes(extra);
    if notes.contains(&note) {
        return;
    }
    notes.push(note);
    if notes.len() > MAX_NOTES {
        notes.drain(..notes.len() - MAX_NOTES);
    }
    extra.insert(AGENT_CHAT_TURN_NOTES_KEY.into(), Value::from(notes));
}

/// The header's pending notes, oldest first.
pub fn turn_notes(extra: &Map<String, Value>) -> Vec<String> {
    extra
        .get(AGENT_CHAT_TURN_NOTES_KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_lists_at_most_ten_entries() {
        let work: Vec<_> = (0..12)
            .map(|index| AgentChatLostWork::subagent(Some("Review"), Some(&format!("t{index}"))))
            .collect();
        let note = lost_background_work_note(AgentChatLostWorkCause::ProviderExit, &work).unwrap();
        assert!(note.starts_with("Note: the agent's process exited"));
        assert!(note.contains("- subagent: Review (id t9)"));
        assert!(!note.contains("(id t10)"));
        assert!(note.ends_with("- and 2 more"));
    }

    #[test]
    fn notes_are_kept_once_and_bounded() {
        let mut extra = Map::new();
        for index in 0..10 {
            push_turn_note(&mut extra, format!("note {index}"));
        }
        push_turn_note(&mut extra, "note 9".into());
        let notes = turn_notes(&extra);
        assert_eq!(notes.len(), 8);
        assert_eq!(notes.first().map(String::as_str), Some("note 2"));
        assert_eq!(notes.last().map(String::as_str), Some("note 9"));
    }

    #[test]
    fn a_label_keeps_its_first_line() {
        assert_eq!(
            label_with_id(Some("Fix it\nmore"), Some("a1"), "x"),
            "Fix it (id a1)"
        );
        assert_eq!(label_with_id(None, None, "sub-agent"), "sub-agent");
    }
}
