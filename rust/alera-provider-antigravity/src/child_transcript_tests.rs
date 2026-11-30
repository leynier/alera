//! Ported from T3 Code's `AntigravityChildWork.test.ts` transcript cases.

use crate::child_transcript::{project, read_tail, Entry};
use serde_json::{json, Value};

const PROMPT: &str = "Read README.md and fix the typo";

fn transcript() -> String {
    let message = |at: &str, text: &str| {
        format!("The following is a <SYSTEM_MESSAGE>...\n\n<SYSTEM_MESSAGE>\n[Message] timestamp={at} sender=root priority=MESSAGE_PRIORITY_HIGH content={text}\n</SYSTEM_MESSAGE>")
    };
    let lines = [
        // The launch envelope the call already shows.
        json!({"step_index":0,"type":"SYSTEM_MESSAGE","status":"DONE","created_at":"2026-11-26T01:33:44Z",
            "content": message("2026-11-26T01:33:44Z", PROMPT)}),
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-11-26T01:33:45Z",
        "thinking":"Inspect README.md first and check lines.",
        "tool_calls":[
            {"name":"read_file","args":{"Path":"\"/project/README.md\""}},
            {"name":"edit_file","args":{"Path":"\"/project/README.md\"","Target":"\"teh\"","Replacement":"\"the\""}},
            {"name":"run_command","args":{"CommandLine":"\"npm test\"","Cwd":"\"/project\"","toolSummary":"\"Run tests\""}},
            {"name":"grep_search","args":{"Query":"\"marker\"","SearchPath":"\"/project/src\""}},
            {"name":"search_web","args":{"query":"\"antigravity acp\""}},
            {"name":"read_url_content","args":{"Url":"\"https://example.com/docs\""}}
        ]}),
        json!({"step_index":2,"type":"GENERIC","status":"DONE",
            "content":"Created At: 2026-11-26T02:33:46+01:00\nCompleted At: 2026-11-26T02:33:47+01:00\n1: teh readme"}),
        json!({"step_index":3,"type":"GENERIC","status":"DONE","content":"Edited README.md"}),
        json!({"step_index":4,"type":"GENERIC","status":"ERROR","error":"Command exited with code 1",
            "content":"Created At: 2026-11-26T02:33:48+01:00\nEncountered error in step execution: Command exited with code 1"}),
        json!({"step_index":5,"type":"GENERIC","status":"DONE","content":"src/index.ts:10:marker"}),
        json!({"step_index":6,"type":"GENERIC","status":"DONE","content":"See https://example.com/acp"}),
        // No result for the fetch: it still runs.
        json!({"step_index":8,"type":"SYSTEM_MESSAGE","status":"DONE",
            "content":"The following is a <SYSTEM_MESSAGE>...\n\n<SYSTEM_MESSAGE>\nReminder: work efficiently.\n</SYSTEM_MESSAGE>"}),
        json!({"step_index":9,"type":"SYSTEM_MESSAGE","status":"DONE",
            "content": message("2026-11-26T01:33:52Z", "Also check CHANGELOG.md")}),
        json!({"step_index":10,"type":"CHECKPOINT","status":"DONE"}),
        json!({"step_index":11,"type":"PLANNER_RESPONSE","status":"DONE",
            "content":"Fixed the typo in README.md and checked CHANGELOG.md."}),
        json!({"step_index":12,"type":"ERROR_MESSAGE","status":"ERROR","error":"Transient warning"}),
    ];
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn kind(entry: &Entry) -> &'static str {
    match entry {
        Entry::Reasoning { .. } => "reasoning",
        Entry::Assistant { .. } => "assistant",
        Entry::User { .. } => "user",
        Entry::Error { .. } => "error",
        Entry::Tool { .. } => "tool",
    }
}

fn tool(entry: &Entry) -> &Value {
    match entry {
        Entry::Tool { update, .. } => update,
        other => panic!("not a tool: {other:?}"),
    }
}

#[test]
fn transcript_steps_become_thinking_tools_messages_and_errors() {
    let live: Vec<Entry> = project(&transcript(), PROMPT, "c:", None, false)
        .into_iter()
        .map(|dated| dated.entry)
        .collect();
    let kinds: Vec<_> = live.iter().map(kind).collect();
    assert_eq!(
        kinds,
        [
            "reasoning",
            "tool",
            "tool",
            "tool",
            "tool",
            "tool",
            "tool",
            "user",
            "assistant",
            "error"
        ]
    );
    assert_eq!(live[0].id(), "c:step:1:thinking");
    let read = tool(&live[1]);
    assert_eq!(read["kind"], "read");
    assert_eq!(read["status"], "completed");
    assert_eq!(read["locations"], json!([{"path": "/project/README.md"}]));
    assert_eq!(read["rawOutput"], "1: teh readme");
    let edit = tool(&live[2]);
    assert_eq!(
        edit["content"],
        json!([{"type":"diff","path":"/project/README.md","oldText":"teh","newText":"the"}])
    );
    let command = tool(&live[3]);
    assert_eq!(command["kind"], "execute");
    assert_eq!(command["status"], "failed");
    assert_eq!(command["command"], "npm test");
    assert_eq!(command["title"], "Run tests");
    assert_eq!(command["rawOutput"], "Command exited with code 1");
    let grep = tool(&live[4]);
    assert_eq!(grep["rawInput"]["pattern"], "marker");
    assert_eq!(grep["locations"], json!([{"path": "/project/src"}]));
    assert_eq!(tool(&live[5])["title"], "Web search");
    assert_eq!(tool(&live[6])["status"], "in_progress");
    assert_eq!(
        live[7],
        Entry::User {
            id: "c:step:9:user".into(),
            text: "Also check CHANGELOG.md".into()
        }
    );
    // A final read settles the fetch that never got a result.
    let last = project(&transcript(), PROMPT, "c:", None, true);
    assert_eq!(tool(&last[6].entry)["status"], "failed");
    // The chat reads each as an ACP tool item.
    let item = alera_provider_acp::tool_item_payload(command);
    assert_eq!(item["itemType"], "command_execution");
    assert_eq!(item["status"], "failed");
}

#[test]
fn a_checkpoint_between_a_call_and_its_result_keeps_them_paired() {
    let lines = [
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE",
            "tool_calls":[{"name":"read_file","args":{"Path":"\"/project/a.ts\""}}]}),
        json!({"step_index":2,"type":"CHECKPOINT","status":"DONE"}),
        json!({"step_index":3,"type":"GENERIC","status":"DONE","content":"export const a = 1;"}),
    ];
    let text = lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let entries = project(&text, "Read a.ts", "", None, false);
    assert_eq!(entries.len(), 1);
    assert_eq!(tool(&entries[0].entry)["rawOutput"], "export const a = 1;");
}

#[test]
fn a_batch_child_is_named_in_its_replies_and_thinking() {
    let lines = [
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"RUNNING",
        "thinking":"Plan","content":"Done"}),
    ];
    let text = lines[0].to_string();
    let entries = project(&text, "", "k:", Some("@shard-1"), false);
    assert_eq!(
        entries[0].entry,
        Entry::Reasoning {
            id: "k:step:1:thinking".into(),
            title: "@shard-1 · Thinking".into(),
            text: "Plan".into(),
            running: true
        }
    );
    assert_eq!(
        entries[1].entry,
        Entry::Assistant {
            id: "k:step:1:assistant".into(),
            text: "**@shard-1**\n\nDone".into()
        }
    );
}

#[test]
fn only_the_tail_of_a_large_transcript_is_read_from_a_line_boundary() {
    let profile = tempfile::tempdir().unwrap();
    let filler = "x".repeat(300);
    let lines: Vec<Value> = (0..40)
        .map(|index| json!({"step_index": index, "type": "PLANNER_RESPONSE", "content": filler}))
        .collect();
    crate::child_testkit::write_transcript(profile.path(), "child", &lines);
    let (tail, cut) = read_tail(profile.path(), "child", 1_000).unwrap();
    assert!(cut);
    assert!(tail.len() <= 1_000);
    // Key order depends on serde_json's `preserve_order`, so check that
    // the cut lands on a whole line instead of on its first key.
    let first = tail.lines().next().unwrap();
    assert!(serde_json::from_str::<Value>(first).is_ok(), "{first}");
    assert!(project(&tail, "", "", None, false).len() >= 2);
    let (whole, cut) = read_tail(profile.path(), "child", 1 << 20).unwrap();
    assert!(!cut);
    assert_eq!(whole.lines().count(), 40);
}

#[cfg(unix)]
#[test]
fn a_linked_transcript_is_not_read() {
    let profile = tempfile::tempdir().unwrap();
    crate::child_testkit::write_transcript(
        profile.path(),
        "other",
        &[json!({"step_index":0,"type":"X"})],
    );
    let brain = profile.path().join("antigravity-acp").join("brain");
    std::os::unix::fs::symlink(brain.join("other"), brain.join("child")).unwrap();
    assert!(read_tail(profile.path(), "child", 1 << 20).is_none());
}
