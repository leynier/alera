//! Fixtures for Antigravity sub-agent records, after T3 Code's
//! `AntigravityChildWork.testkit.ts` and the agy 1.5.12–1.5.19 record shapes
//! its tests mirror.

use serde_json::{json, Value};
use std::path::Path;

pub(crate) const ROOT: &str = "7d40e54d-5977-4239-940b-246cdd81a12b";
pub(crate) const CHILD: &str = "a357bf2720914589dd1ec49f7a816115";
pub(crate) const ROLE: &str = "Readme Reader";
pub(crate) const PROMPT: &str = "Read README.md and report the marker";
pub(crate) const CALL: &str = "call_11340266277043349041";

pub(crate) fn write_json(profile: &Path, segments: &[&str], value: &Value) {
    let mut path = profile.join("antigravity-acp").join("brain");
    for segment in segments {
        path.push(segment);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, value.to_string()).unwrap();
}

pub(crate) fn write_transcript(profile: &Path, conversation: &str, lines: &[Value]) {
    let path = profile
        .join("antigravity-acp")
        .join("brain")
        .join(conversation)
        .join(".system_generated")
        .join("logs");
    std::fs::create_dir_all(&path).unwrap();
    let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(path.join("transcript.jsonl"), body).unwrap();
}

/// A detached child of `ROOT`: its record and the parent's launching call
/// in its inbox.
pub(crate) fn detached_child(profile: &Path, child: &str, call: &str, role: &str, state: &str) {
    let record = format!("{child}.json");
    write_json(
        profile,
        &[ROOT, ".system_generated", "subagents", &record],
        &json!({
            "conversationId": child,
            "subagentDescriptor": {"typeName": "research", "role": role},
            "state": state,
        }),
    );
    write_json(
        profile,
        &[child, ".system_generated", "messages", "launch.json"],
        &json!({
            "sender": ROOT,
            "content": PROMPT,
            "sourceMetadata": {"tool": {
                "conversationId": ROOT,
                "stepIndex": 2,
                "toolCall": {
                    "id": call,
                    "name": "invoke_subagent",
                    "argumentsJson": json!({"TypeName": "research", "Role": role, "Prompt": PROMPT}).to_string(),
                },
            }},
        }),
    );
    write_json(
        profile,
        &[child, ".system_generated", "messages", "read.json"],
        &json!({"launch": true}),
    );
}

/// agy 1.5.19's notice for a child that ended its turn without
/// `send_message`: the record stays alive.
pub(crate) fn idle_notice(profile: &Path, child: &str) {
    write_json(
        profile,
        &[ROOT, ".system_generated", "messages", "idle.json"],
        &json!({
            "id": "idle",
            "recipient": ROOT,
            "sender": "system",
            "priority": "MESSAGE_PRIORITY_HIGH",
            "content": format!("Subagent {child} has gone idle. This was the subagent's most recent response: PONG"),
            "sourceMetadata": {"conversationId": child, "stepIndex": 1, "rootConversationId": ROOT},
        }),
    );
}

pub(crate) fn transcript_lines() -> Vec<Value> {
    vec![
        json!({"step_index": 0, "type": "SYSTEM_MESSAGE", "status": "DONE",
            "content": format!("<SYSTEM_MESSAGE>\n[Message] sender={ROOT} content={PROMPT}\n</SYSTEM_MESSAGE>")}),
        // The runtime stores each argument value as JSON text.
        json!({"step_index": 1, "type": "PLANNER_RESPONSE", "status": "DONE",
            "thinking": "Open the README first.",
            "tool_calls": [{"name": "read_file", "args": {"Path": "\"/project/README.md\""}}]}),
        json!({"step_index": 2, "type": "GENERIC", "status": "DONE",
            "content": "Created At: 2026-11-01T10:00:00Z\n2: MAGIC_TOKEN=probe-38478-ok"}),
        json!({"step_index": 3, "type": "PLANNER_RESPONSE", "status": "DONE",
            "content": "marker 4242 found"}),
    ]
}
