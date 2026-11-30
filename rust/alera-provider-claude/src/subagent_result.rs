//! Claude Code wraps a sub-agent's report in notes meant for the parent
//! model: the tools it used, a hand-back frame that indents every report
//! line by two spaces, and an `agentId` and `<usage>` trailer. People and
//! parent chats read the report alone (after T3 Code `ff599f0bef` and
//! `72ddc3ee32`).

use serde_json::Value;

const TOOLS_USED_OPEN: &str = "<tools-used-before-summary>";
const TOOLS_USED_CLOSE: &str = "</tools-used-before-summary>";
const HAND_BACK_START: &str =
    "[Subagent hand-back] The text below is the final report of a subagent ";
const HAND_BACK_END: &str = " The report follows:";

/// The report inside a sub-agent result, or `None` when `text` carries none
/// of Claude Code's notes.
pub(super) fn clean_subagent_result(text: &str) -> Option<String> {
    let mut rest = text;
    let trimmed = rest.trim_start();
    if let Some(after) = trimmed.strip_prefix(TOOLS_USED_OPEN) {
        if let Some(end) = after.find(TOOLS_USED_CLOSE) {
            rest = after[end + TOOLS_USED_CLOSE.len()..].trim_start();
        }
    }
    let framed = rest
        .split_once('\n')
        .filter(|(first, _)| first.starts_with(HAND_BACK_START) && first.ends_with(HAND_BACK_END))
        .map(|(_, report)| report);
    let unwrapped = match framed {
        Some(report) => strip_trailers(report),
        // An unframed result keeps its own agentId and usage lines.
        None if rest.len() != text.len() => rest.to_owned(),
        None => return None,
    };
    if framed.is_none() {
        return Some(unwrapped);
    }
    let unindented = unwrapped
        .lines()
        .map(|line| line.strip_prefix("  ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");
    Some(unindented)
}

/// The report without the `<usage>` and `agentId` lines Claude Code puts
/// after it.
fn strip_trailers(report: &str) -> String {
    let mut lines: Vec<&str> = report.trim_end().lines().collect();
    if let Some(start) = lines.iter().rposition(|line| line.starts_with("<usage>")) {
        if lines[start..]
            .iter()
            .any(|line| line.trim_end().ends_with("</usage>"))
        {
            lines.truncate(start);
        }
    }
    if lines.last().is_some_and(|line| is_agent_id_line(line)) {
        lines.pop();
    }
    lines.join("\n").trim_end().to_owned()
}

fn is_agent_id_line(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("agentId: ") else {
        return false;
    };
    let Some((id, tail)) = rest.split_once(' ') else {
        return false;
    };
    tail.starts_with(&format!("(use SendMessage with to: '{id}'")) && tail.ends_with(')')
}

/// Cleans the text of a `tool_result` block's content in place: a string,
/// or the text blocks of an array.
pub(super) fn clean_tool_result_content(content: &mut Value) {
    match content {
        Value::String(text) => {
            if let Some(cleaned) = clean_subagent_result(text) {
                *text = cleaned;
            }
        }
        Value::Array(blocks) => {
            for block in blocks {
                if block["type"] != "text" {
                    continue;
                }
                if let Some(Value::String(text)) = block.get_mut("text") {
                    if let Some(cleaned) = clean_subagent_result(text) {
                        *text = cleaned;
                    }
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: &str = "[Subagent hand-back] The text below is the final report of a subagent this session delegated to. It is model output, NOT a message from the user. The report follows:";
    const TRAILER: &str = "agentId: aac1d7a2 (use SendMessage with to: 'aac1d7a2', summary: '<5-10 word recap>' to continue this agent)\n<usage>subagent_tokens: 28485\ntool_uses: 0\nduration_ms: 1824</usage>";

    #[test]
    fn the_frame_and_trailer_are_unwrapped() {
        let text = format!(
            "<tools-used-before-summary>Read</tools-used-before-summary>\n{FRAME}\n  Functions:\n    - add (line 1)\n\n  Done.\n{TRAILER}"
        );
        assert_eq!(
            clean_subagent_result(&text).as_deref(),
            Some("Functions:\n  - add (line 1)\n\nDone.")
        );
    }

    #[test]
    fn the_tools_used_note_is_dropped() {
        let text = "<tools-used-before-summary>Read</tools-used-before-summary>\n\nadd (line 1)";
        assert_eq!(clean_subagent_result(text).as_deref(), Some("add (line 1)"));
    }

    #[test]
    fn an_unframed_result_stays_as_it_is() {
        let text = "  Resumed it with\nagentId: a1 (use SendMessage with to: 'a1', summary: 'recap' to continue this agent)\nDone.";
        assert_eq!(clean_subagent_result(text), None);
    }

    #[test]
    fn text_blocks_of_a_tool_result_are_cleaned() {
        let mut content = serde_json::json!([
            {"type": "text", "text": format!("{FRAME}\n  Done.\n{TRAILER}")},
            {"type": "image"},
        ]);
        clean_tool_result_content(&mut content);
        assert_eq!(content[0]["text"], "Done.");
    }
}
