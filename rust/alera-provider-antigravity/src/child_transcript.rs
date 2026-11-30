//! A child conversation's `transcript.jsonl` as timeline entries, after
//! T3 Code's `transcriptToSubagentEntries` (`8bf40d6c61`): thinking, tool
//! calls paired with the result steps that follow them, follow-up messages,
//! replies and errors. Only the tail is read, starting on a line boundary.

use crate::child_records::managed;
use crate::child_tools::tool_update;
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) const TRANSCRIPT_BYTE_CAP: u64 = 256 * 1024;
pub(crate) const BATCH_TRANSCRIPT_BYTES: u64 = 512 * 1024;
const STEP_TEXT_CAP: usize = 4_000;
const REASONING_TEXT_CAP: usize = 16_000;
const ASSISTANT_TEXT_CAP: usize = 32_000;

const NON_TOOL_RESULT_STEPS: &[&str] = &[
    "PLANNER_RESPONSE",
    "SYSTEM_MESSAGE",
    "USER_INPUT",
    "CHECKPOINT",
    "ERROR_MESSAGE",
];

/// One transcript line.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub(crate) index: u64,
    pub(crate) kind: String,
    pub(crate) status: Option<String>,
    pub(crate) created_at: Option<String>,
    pub(crate) thinking: Option<String>,
    pub(crate) content: Option<String>,
    pub(crate) error: Option<String>,
    pub(crate) tool_calls: Vec<(String, Value)>,
}

fn step(line: &str) -> Option<Step> {
    let value: Value = serde_json::from_str(line).ok()?;
    let field = |key: &str| -> Result<Option<String>, ()> {
        match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text.clone())),
            Some(_) => Err(()),
        }
    };
    let tool_calls = match value.get("tool_calls") {
        None => Vec::new(),
        Some(Value::Array(calls)) => calls
            .iter()
            .map(|call| {
                let name = call.get("name")?.as_str()?.to_owned();
                Some((name, call.get("args").cloned().unwrap_or(Value::Null)))
            })
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };
    Some(Step {
        index: value.get("step_index")?.as_u64()?,
        kind: value.get("type")?.as_str()?.to_owned(),
        status: field("status").ok()?,
        created_at: field("created_at").ok()?,
        thinking: field("thinking").ok()?,
        content: field("content").ok()?,
        error: field("error").ok()?,
        tool_calls,
    })
}

/// A timeline entry, keyed by its item id.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Entry {
    Reasoning {
        id: String,
        title: String,
        text: String,
        running: bool,
    },
    Assistant {
        id: String,
        text: String,
    },
    User {
        id: String,
        text: String,
    },
    Error {
        id: String,
        message: String,
    },
    /// An ACP `tool_call` update.
    Tool {
        id: String,
        update: Value,
    },
}

impl Entry {
    pub(crate) fn id(&self) -> &str {
        match self {
            Self::Reasoning { id, .. }
            | Self::Assistant { id, .. }
            | Self::User { id, .. }
            | Self::Error { id, .. }
            | Self::Tool { id, .. } => id,
        }
    }
}

/// An entry with the time its step names, for ordering a batch.
#[derive(Debug, Clone)]
pub(crate) struct Dated {
    pub(crate) entry: Entry,
    pub(crate) created_at: Option<String>,
}

pub(crate) fn cap(text: &str, limit: usize) -> String {
    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn trimmed(text: Option<&String>) -> Option<&str> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty())
}

/// The body of an inter-agent `<SYSTEM_MESSAGE>[Message] ... content=...`.
fn delivered_message(content: Option<&String>) -> Option<String> {
    let content = content?;
    let inner = system_message_body(content).or_else(|| {
        let trimmed = content.trim_start();
        trimmed.starts_with("[Message]").then(|| content.trim())
    })?;
    let (_, text) = inner.split_once(" content=")?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Linear scan: transcript content is untrusted.
fn system_message_body(content: &str) -> Option<&str> {
    const OPEN: &str = "<SYSTEM_MESSAGE>";
    let mut from = 0;
    while let Some(found) = content[from..].find(OPEN) {
        let open = from + found;
        let after = &content[open + OPEN.len()..];
        let rest = after.trim_start();
        let gap = &after[..after.len() - rest.len()];
        if gap.contains('\n') && rest.starts_with("[Message]") {
            let body = rest
                .find("</SYSTEM_MESSAGE>")
                .map_or(rest, |close| &rest[..close]);
            return Some(body.trim());
        }
        from = open + 1;
    }
    None
}

/// Projects a transcript. `prefix` scopes item ids to the child, and
/// `label` names the child in a batch. `finalize` settles what still runs.
pub(crate) fn project(
    contents: &str,
    prompt: &str,
    prefix: &str,
    label: Option<&str>,
    finalize: bool,
) -> Vec<Dated> {
    let steps: Vec<Step> = contents.lines().filter_map(step).collect();
    let launch = prompt.trim();
    let mut out: Vec<Dated> = Vec::new();
    let mut push = |entry: Entry, created_at: Option<String>| out.push(Dated { entry, created_at });
    let mut index = 0;
    while index < steps.len() {
        let step = &steps[index];
        let id = |suffix: &str| format!("{prefix}step:{}:{suffix}", step.index);
        let at = step.created_at.clone();
        index += 1;
        match step.kind.as_str() {
            "CHECKPOINT" => {}
            "SYSTEM_MESSAGE" => {
                let launched = step.index == 0
                    && (launch.is_empty()
                        || step.content.as_deref().is_some_and(|c| c.contains(launch)));
                if launched {
                    continue;
                }
                if let Some(text) = delivered_message(step.content.as_ref()) {
                    let text = cap(&text, ASSISTANT_TEXT_CAP);
                    push(
                        Entry::User {
                            id: id("user"),
                            text,
                        },
                        at,
                    );
                }
            }
            "USER_INPUT" => {
                if let Some(text) = trimmed(step.content.as_ref()) {
                    let text = cap(text, ASSISTANT_TEXT_CAP);
                    push(
                        Entry::User {
                            id: id("user"),
                            text,
                        },
                        at,
                    );
                }
            }
            "ERROR_MESSAGE" => {
                let message = trimmed(step.error.as_ref()).or(trimmed(step.content.as_ref()));
                if let Some(message) = message {
                    let message = cap(message, STEP_TEXT_CAP);
                    push(
                        Entry::Error {
                            id: id("error"),
                            message,
                        },
                        at,
                    );
                }
            }
            "PLANNER_RESPONSE" => {
                if let Some(thinking) = trimmed(step.thinking.as_ref()) {
                    let running = !finalize && is_running(step.status.as_deref());
                    let title = label.map_or("Thinking".to_owned(), |l| format!("{l} · Thinking"));
                    let text = cap(thinking, REASONING_TEXT_CAP);
                    let entry = Entry::Reasoning {
                        id: id("thinking"),
                        title,
                        text,
                        running,
                    };
                    push(entry, at.clone());
                }
                if let Some(content) = trimmed(step.content.as_ref()) {
                    let capped = cap(content, ASSISTANT_TEXT_CAP);
                    let text = label.map_or(capped.clone(), |l| format!("**{l}**\n\n{capped}"));
                    push(
                        Entry::Assistant {
                            id: id("assistant"),
                            text,
                        },
                        at.clone(),
                    );
                }
                if step.tool_calls.is_empty() {
                    continue;
                }
                // Each call pairs with the next result step, up to a boundary.
                let mut results: Vec<&Step> = Vec::new();
                while index < steps.len() && results.len() < step.tool_calls.len() {
                    let candidate = &steps[index];
                    if candidate.kind == "CHECKPOINT" {
                        index += 1;
                        continue;
                    }
                    if NON_TOOL_RESULT_STEPS.contains(&candidate.kind.as_str()) {
                        break;
                    }
                    results.push(candidate);
                    index += 1;
                }
                for (call, (name, args)) in step.tool_calls.iter().enumerate() {
                    let item = id(&format!("tool:{call}"));
                    let result = results.get(call).copied();
                    let update = tool_update(&item, name, args, result, finalize);
                    let when = result.and_then(|r| r.created_at.clone()).or(at.clone());
                    push(Entry::Tool { id: item, update }, when);
                }
            }
            _ => {
                // A standalone error step still shows.
                if step
                    .status
                    .as_deref()
                    .map(str::trim)
                    .map(str::to_ascii_uppercase)
                    == Some("ERROR".into())
                {
                    let message = trimmed(step.error.as_ref())
                        .map(str::to_owned)
                        .or_else(|| crate::child_tools::clean_result(step.content.as_deref()));
                    if let Some(message) = message.filter(|m| !m.trim().is_empty()) {
                        let message = cap(message.trim(), STEP_TEXT_CAP);
                        push(
                            Entry::Error {
                                id: id("error"),
                                message,
                            },
                            at,
                        );
                    }
                }
            }
        }
    }
    out
}

pub(crate) fn is_running(status: Option<&str>) -> bool {
    matches!(
        status.map(|s| s.trim().to_ascii_uppercase()).as_deref(),
        Some("RUNNING" | "PENDING" | "IN_PROGRESS")
    )
}

/// The tail of child `conversation`'s transcript at its own profile path,
/// at most `byte_cap` bytes from a line boundary, and whether it was cut.
pub(crate) fn read_tail(root: &Path, conversation: &str, byte_cap: u64) -> Option<(String, bool)> {
    let segments = [
        "antigravity-acp",
        "brain",
        conversation,
        ".system_generated",
        "logs",
        "transcript.jsonl",
    ];
    let path = managed(root, &segments, true)?;
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    let tail_start = size.saturating_sub(byte_cap);
    // One extra byte tells whether the tail starts on a line boundary.
    let read_start = tail_start.saturating_sub(1);
    file.seek(SeekFrom::Start(read_start)).ok()?;
    let mut bytes = Vec::with_capacity((size - read_start) as usize);
    file.take(size - read_start).read_to_end(&mut bytes).ok()?;
    let mut start = 0;
    if tail_start > 0 {
        let Some(newline) = bytes.iter().position(|byte| *byte == b'\n') else {
            return Some((String::new(), true));
        };
        start = newline + 1;
    }
    Some((
        String::from_utf8_lossy(&bytes[start..]).into_owned(),
        tail_start > 0,
    ))
}
