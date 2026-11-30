//! What agy 1.5 records about the sub-agents a session launched, after T3
//! Code's `AntigravityChildWork.ts` (`066be30005`, `194726492b`,
//! `4a8f2be96a`, `1068d8a6c6`). A detached child has a record under the
//! parent's `brain/<root>/.system_generated/subagents/<child>.json`, and its
//! own inbox (`brain/<child>/.system_generated/messages/*.json`) holds the
//! parent's launching `invoke_subagent` or `swarm` call. A child is done, or
//! waits for guidance, once its message or idle notice is in the parent's
//! inbox, its record says it was killed, or the swarm roster parks or kills
//! it.
//!
//! Every read fails closed: a link, an oversized file or an unreadable inbox
//! proves nothing. The pre-1.5 SQLite `INVOKE_SUBAGENT` lookup is not ported,
//! as Alera refuses runtimes before 1.5.

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub(crate) const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_MESSAGE_FILES: usize = 256;
const MAX_DETACHED_CHILDREN: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) role: String,
    pub(crate) prompt: String,
}

/// The children one launching call started, each with its launch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChildRecord {
    pub(crate) children: Vec<(String, Launch)>,
}

/// A native conversation id: what agy names its sessions and children.
pub(crate) fn is_native_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// An entry at its literal path below the canonical profile `root`: every
/// component exists with the expected type and none is a link, so it cannot
/// point at another child's records.
pub(crate) fn managed(root: &Path, segments: &[&str], file: bool) -> Option<PathBuf> {
    let mut current = std::fs::canonicalize(root).ok()?;
    for (index, segment) in segments.iter().enumerate() {
        current.push(segment);
        let meta = std::fs::symlink_metadata(&current).ok()?;
        let expect_file = file && index + 1 == segments.len();
        let right_type = if expect_file {
            meta.is_file()
        } else {
            meta.is_dir()
        };
        if meta.file_type().is_symlink() || !right_type {
            return None;
        }
    }
    Some(current)
}

fn system_dir<'a>(conversation: &'a str, rest: &[&'a str]) -> Vec<&'a str> {
    let mut segments = vec![
        "antigravity-acp",
        "brain",
        conversation,
        ".system_generated",
    ];
    segments.extend_from_slice(rest);
    segments
}

fn read_bounded(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > MAX_FILE_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn read_json(root: &Path, segments: &[&str]) -> Option<Value> {
    let path = managed(root, segments, true)?;
    serde_json::from_str(&read_bounded(&path)?).ok()
}

fn text<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer).and_then(Value::as_str)
}

/// One message in a conversation's inbox.
#[derive(Debug, Clone)]
struct Message {
    sender: String,
    content: Option<String>,
    conversation_id: Option<String>,
    tool_conversation_id: Option<String>,
    call: Option<(String, String, Option<String>)>,
}

fn message(value: &Value) -> Option<Message> {
    let sender = value.get("sender")?.as_str()?.to_owned();
    let call = value.pointer("/sourceMetadata/tool/toolCall").map(|call| {
        Some((
            call.get("id")?.as_str()?.to_owned(),
            call.get("name")?.as_str()?.to_owned(),
            call.get("argumentsJson")
                .and_then(Value::as_str)
                .map(str::to_owned),
        ))
    });
    Some(Message {
        sender,
        content: value
            .get("content")
            .and_then(Value::as_str)
            .map(str::to_owned),
        conversation_id: text(value, "/sourceMetadata/conversationId").map(str::to_owned),
        tool_conversation_id: text(value, "/sourceMetadata/tool/conversationId").map(str::to_owned),
        // A call that does not decode makes the message unreadable.
        call: match call {
            Some(Some(call)) => Some(call),
            Some(None) => return None,
            None => None,
        },
    })
}

/// A conversation's inbox. `Err` past a bound or on a file it cannot read,
/// so nothing is proven; `read.json` holds read receipts, not a message.
fn read_inbox(root: &Path, conversation: &str) -> Result<Vec<Message>, ()> {
    let directory = system_dir(conversation, &["messages"]);
    let Some(inbox) = managed(root, &directory, false) else {
        return Ok(Vec::new());
    };
    let mut names: Vec<String> = std::fs::read_dir(inbox)
        .map_err(|_| ())?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".json") && name != "read.json")
        .collect();
    if names.len() > MAX_MESSAGE_FILES {
        return Err(());
    }
    names.sort();
    names
        .iter()
        .map(|name| {
            let mut segments = directory.clone();
            segments.push(name);
            read_json(root, &segments)
                .as_ref()
                .and_then(message)
                .ok_or(())
        })
        .collect()
}

fn detached_child_ids(root: &Path, session: &str) -> Option<Vec<String>> {
    let directory = managed(root, &system_dir(session, &["subagents"]), false)?;
    let mut ids: Vec<String> = std::fs::read_dir(directory)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter_map(|name| name.strip_suffix(".json").map(str::to_owned))
        .filter(|id| is_native_id(id))
        .collect();
    ids.sort();
    (ids.len() <= MAX_DETACHED_CHILDREN).then_some(ids)
}

/// A detached child's record: `(state, descriptor role)`.
fn detached_record(
    root: &Path,
    session: &str,
    child: &str,
) -> Option<(Option<String>, Option<String>)> {
    let name = format!("{child}.json");
    let record = read_json(root, &system_dir(session, &["subagents", &name]))?;
    let own = record.get("conversationId").and_then(Value::as_str);
    if own.is_some_and(|own| own != child) {
        return None;
    }
    Some((
        record
            .get("state")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text(&record, "/subagentDescriptor/role").map(str::to_owned),
    ))
}

/// The parent's launching call in a child's message, if it is one.
fn launch_call<'a>(
    message: &'a Message,
    session: &str,
) -> Option<&'a (String, String, Option<String>)> {
    let call = message.call.as_ref()?;
    let own_parent = message
        .tool_conversation_id
        .as_deref()
        .is_none_or(|parent| parent == session);
    (message.sender == session
        && own_parent
        && matches!(call.1.as_str(), "invoke_subagent" | "swarm"))
    .then_some(call)
}

/// `@name` from a swarm worker's `Swarm Worker (name)` role.
fn swarm_label(role: Option<&str>) -> Option<String> {
    let role = role?.trim();
    let name = role.strip_prefix("Swarm Worker (")?.strip_suffix(')')?;
    Some(format!("@{}", name.trim()))
}

/// The children the launching call `call_id` of `session` started, proven
/// by their own inboxes: one `invoke_subagent` child, or the workers one
/// `swarm add` started, in name order.
pub(crate) fn find_record(
    root: &Path,
    session: &str,
    call_id: &str,
    child_session: Option<&str>,
    launch: &Launch,
) -> Option<ChildRecord> {
    if !is_native_id(session) {
        return None;
    }
    let detached = find_detached(root, session, call_id);
    if detached.is_some() {
        return detached;
    }
    let child = child_session.filter(|child| is_native_id(child))?;
    Some(ChildRecord {
        children: vec![(child.to_owned(), launch.clone())],
    })
}

fn find_detached(root: &Path, session: &str, call_id: &str) -> Option<ChildRecord> {
    let ids = detached_child_ids(root, session)?;
    let mut matches: Vec<(bool, String, Launch)> = Vec::new();
    for child in ids {
        // An unreadable sibling inbox could also claim the call.
        let inbox = read_inbox(root, &child).ok()?;
        let Some(message) = inbox
            .iter()
            .find(|message| launch_call(message, session).is_some_and(|call| call.0 == call_id))
        else {
            continue;
        };
        let (_, role) = detached_record(root, session, &child)?;
        let (_, name, arguments) = message.call.clone()?;
        let swarm = name == "swarm";
        let launches: Vec<Launch> = arguments
            .and_then(|json| serde_json::from_str::<Value>(&json).ok())
            .map(|input| alera_provider_acp::antigravity_subagent_launches(&input))
            .unwrap_or_default()
            .into_iter()
            .map(|(role, prompt)| Launch { role, prompt })
            .collect();
        let content = message.content.clone().unwrap_or_default();
        let label = swarm_label(role.as_deref());
        let matched = match (&label, swarm) {
            (Some(label), true) => launches
                .iter()
                .find(|launch| launch.role.starts_with(label.as_str()))
                .cloned()
                .or_else(|| {
                    Some(Launch {
                        role: label.clone(),
                        prompt: message
                            .content
                            .clone()
                            .or_else(|| launches.first().map(|launch| launch.prompt.clone()))
                            .unwrap_or_default(),
                    })
                }),
            _ => launches.first().cloned(),
        };
        let launch = matched.unwrap_or_else(|| Launch {
            role: label.or(role).unwrap_or_default(),
            prompt: content,
        });
        matches.push((swarm, child, launch));
    }
    if matches.len() > 1 && !matches.iter().all(|(swarm, ..)| *swarm) {
        return None;
    }
    if matches.is_empty() {
        return None;
    }
    matches.sort_by(|left, right| natural_cmp(&left.2.role, &right.2.role));
    Some(ChildRecord {
        children: matches
            .into_iter()
            .map(|(_, child, launch)| (child, launch))
            .collect(),
    })
}

/// Orders names with numbers by their value (`w-2` before `w-10`).
fn natural_cmp(left: &str, right: &str) -> std::cmp::Ordering {
    fn chunks(text: &str) -> Vec<(bool, String)> {
        let mut out: Vec<(bool, String)> = Vec::new();
        for c in text.chars() {
            let digit = c.is_ascii_digit();
            match out.last_mut() {
                Some((kind, chunk)) if *kind == digit => chunk.push(c),
                _ => out.push((digit, c.to_string())),
            }
        }
        out
    }
    let (left, right) = (chunks(left), chunks(right));
    for (a, b) in left.iter().zip(&right) {
        let order = match (a.0, b.0) {
            (true, true) => {
                let (x, y) = (a.1.trim_start_matches('0'), b.1.trim_start_matches('0'));
                x.len().cmp(&y.len()).then_with(|| x.cmp(y))
            }
            _ => a.1.cmp(&b.1),
        };
        if order.is_ne() {
            return order;
        }
    }
    left.len().cmp(&right.len())
}

/// Swarm members by conversation: `(killed, parked)`. The coordinator is
/// the parent itself.
fn swarm_members(root: &Path, session: &str) -> HashMap<String, (bool, bool)> {
    let Some(roster) = read_json(root, &system_dir(session, &["swarm", "members.json"])) else {
        return HashMap::new();
    };
    let Some(members) = roster.get("members").and_then(Value::as_object) else {
        return HashMap::new();
    };
    let field =
        |member: &Value, key: &str| member.get(key).and_then(Value::as_str).map(str::to_owned);
    members
        .values()
        .filter_map(|member| {
            let conversation = field(member, "conversation_id").filter(|id| is_native_id(id))?;
            if field(member, "role").as_deref() == Some("coordinator") {
                return None;
            }
            let killed = field(member, "desired_state").as_deref() == Some("KILLED")
                || field(member, "phase").as_deref() == Some("KILLED");
            let parked = matches!(
                field(member, "wake_mode").as_deref(),
                Some("mentions" | "anything")
            );
            Some((conversation, (killed, parked)))
        })
        .collect()
}

/// The launching call ids among `call_ids` whose children still work:
/// neither reported back in the parent's inbox, killed, nor parked. Empty
/// when the records prove nothing.
pub(crate) fn children_at_work(root: &Path, session: &str, call_ids: &[String]) -> Vec<String> {
    if !is_native_id(session) {
        return Vec::new();
    }
    let Some(ids) = detached_child_ids(root, session) else {
        return Vec::new();
    };
    let Ok(parent_inbox) = read_inbox(root, session) else {
        return Vec::new();
    };
    // A child that ends its turn without send_message is reported by the
    // runtime's "has gone idle" notice, which names it only in metadata.
    let reported: Vec<Option<String>> = parent_inbox
        .iter()
        .map(|message| match message.sender.as_str() {
            "system" => message.conversation_id.clone(),
            sender => Some(sender.to_owned()),
        })
        .collect();
    let members = swarm_members(root, session);
    let mut at_work: Vec<String> = Vec::new();
    for child in ids {
        if reported
            .iter()
            .any(|id| id.as_deref() == Some(child.as_str()))
        {
            continue;
        }
        if members
            .get(&child)
            .is_some_and(|(killed, parked)| *killed || *parked)
        {
            continue;
        }
        // `manage_subagents` kill only marks the record.
        let state = detached_record(root, session, &child).and_then(|(state, _)| state);
        if state.as_deref() == Some("SUBAGENT_STATE_KILLED") {
            continue;
        }
        let direct = format!("swarm:{child}");
        if call_ids.contains(&direct) && !at_work.contains(&direct) {
            at_work.push(direct);
        }
        let Ok(inbox) = read_inbox(root, &child) else {
            return Vec::new();
        };
        for message in &inbox {
            if let Some((id, ..)) = launch_call(message, session) {
                if call_ids.contains(id) && !at_work.contains(id) {
                    at_work.push(id.clone());
                }
            }
        }
    }
    at_work
}
