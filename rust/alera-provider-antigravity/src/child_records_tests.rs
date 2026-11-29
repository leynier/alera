//! Ported from T3 Code's `AntigravityChildWork.test.ts` detached-record cases.

use crate::child_records::{children_at_work, find_record, Launch};
use crate::child_testkit::*;
use serde_json::json;

fn launch(role: &str, prompt: &str) -> Launch {
    Launch {
        role: role.into(),
        prompt: prompt.into(),
    }
}

fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn a_detached_launch_is_found_through_the_childs_inbox() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let sibling = "b468c0e1-d2f3-4a5b-6c7d-8e9f0a1b2c3d";
    detached_child(root, CHILD, CALL, ROLE, "SUBAGENT_STATE_ALIVE");
    // A sibling without argumentsJson keeps its descriptor role and content.
    write_json(
        root,
        &[
            ROOT,
            ".system_generated",
            "subagents",
            &format!("{sibling}.json"),
        ],
        &json!({"conversationId": sibling, "subagentDescriptor": {"role": "Line Counter"}}),
    );
    write_json(
        root,
        &[sibling, ".system_generated", "messages", "launch.json"],
        &json!({"sender": ROOT, "content": "Count lines in README.md",
            "sourceMetadata": {"tool": {"toolCall": {"id": "call_2", "name": "invoke_subagent"}}}}),
    );
    // A follow-up send_message is not a launch.
    write_json(
        root,
        &[sibling, ".system_generated", "messages", "followup.json"],
        &json!({"sender": ROOT, "content": "Also check LICENSE",
            "sourceMetadata": {"tool": {"toolCall": {"id": "call_followup", "name": "send_message"}}}}),
    );
    let none = launch("", "");
    let first = find_record(root, ROOT, CALL, None, &none).unwrap();
    assert_eq!(
        first.children,
        vec![(CHILD.to_owned(), launch(ROLE, PROMPT))]
    );
    let second = find_record(root, ROOT, "call_2", None, &none).unwrap();
    assert_eq!(
        second.children,
        vec![(
            sibling.to_owned(),
            launch("Line Counter", "Count lines in README.md")
        )]
    );
    assert!(find_record(root, ROOT, "call_unknown", None, &none).is_none());
    assert!(find_record(root, ROOT, "call_followup", None, &none).is_none());
    // A swarm worker's own conversation id still proves its child.
    let swarm = find_record(
        root,
        ROOT,
        "call_swarm",
        Some("conv-9"),
        &launch("@w", "go"),
    )
    .unwrap();
    assert_eq!(
        swarm.children,
        vec![("conv-9".to_owned(), launch("@w", "go"))]
    );
    // Another child claiming the same call makes ownership unproven.
    write_json(
        root,
        &[sibling, ".system_generated", "messages", "dup.json"],
        &json!({"sender": ROOT, "content": PROMPT,
            "sourceMetadata": {"tool": {"toolCall": {"id": CALL, "name": "invoke_subagent"}}}}),
    );
    assert!(find_record(root, ROOT, CALL, None, &none).is_none());
}

#[test]
fn a_killed_child_is_no_longer_at_work() {
    let profile = tempfile::tempdir().unwrap();
    let killed = "0a591388-d9d9-439d-a2a0-90932fd25b39";
    detached_child(
        profile.path(),
        CHILD,
        "call_alive",
        ROLE,
        "SUBAGENT_STATE_ALIVE",
    );
    detached_child(
        profile.path(),
        killed,
        "call_killed",
        ROLE,
        "SUBAGENT_STATE_KILLED",
    );
    let calls = ids(&["call_alive", "call_killed"]);
    assert_eq!(
        children_at_work(profile.path(), ROOT, &calls),
        ["call_alive"]
    );
}

#[test]
fn a_child_that_reported_or_went_idle_is_no_longer_at_work() {
    let profile = tempfile::tempdir().unwrap();
    detached_child(
        profile.path(),
        CHILD,
        "call_idle",
        "self",
        "SUBAGENT_STATE_ALIVE",
    );
    let calls = ids(&["call_idle"]);
    assert_eq!(
        children_at_work(profile.path(), ROOT, &calls),
        ["call_idle"]
    );
    idle_notice(profile.path(), CHILD);
    assert!(children_at_work(profile.path(), ROOT, &calls).is_empty());
    // A reply the child sent itself counts the same.
    let other = tempfile::tempdir().unwrap();
    detached_child(
        other.path(),
        CHILD,
        "call_idle",
        "self",
        "SUBAGENT_STATE_ALIVE",
    );
    write_json(
        other.path(),
        &[ROOT, ".system_generated", "messages", "reply.json"],
        &json!({"sender": CHILD, "content": "PONG"}),
    );
    assert!(children_at_work(other.path(), ROOT, &calls).is_empty());
}

#[test]
fn swarm_workers_follow_the_roster_and_keep_their_names_in_order() {
    let profile = tempfile::tempdir().unwrap();
    let root = profile.path();
    let workers = [
        (
            "11111111-1111-4000-8000-111111111111",
            "shard-1",
            "call_batch",
        ),
        (
            "22222222-2222-4000-8000-222222222222",
            "shard-2",
            "call_batch",
        ),
        (
            "33333333-3333-4000-8000-333333333333",
            "retired",
            "call_retired",
        ),
    ];
    let args = json!({"action":"add","name":"shard","brief":"Inspect shard","tasks":["First shard","Second shard"]});
    for (conversation, name, call) in workers {
        write_json(
            root,
            &[
                ROOT,
                ".system_generated",
                "subagents",
                &format!("{conversation}.json"),
            ],
            &json!({"conversationId": conversation, "state": "SUBAGENT_STATE_ALIVE",
                "subagentDescriptor": {"typeName": "self", "role": format!("Swarm Worker ({name})")}}),
        );
        write_json(
            root,
            &[conversation, ".system_generated", "messages", "launch.json"],
            &json!({"sender": ROOT, "content": format!("Task for {name}"),
                "sourceMetadata": {"tool": {"conversationId": ROOT,
                    "toolCall": {"id": call, "name": "swarm", "argumentsJson": args.to_string()}}}}),
        );
    }
    write_json(
        root,
        &[ROOT, ".system_generated", "swarm", "members.json"],
        &json!({"members": {
            "coordinator": {"conversation_id": ROOT, "role": "coordinator", "wake_mode": "mentions"},
            "shard-1": {"conversation_id": workers[0].0, "role": "worker", "wake_mode": "mentions"},
            "shard-2": {"conversation_id": workers[1].0, "role": "worker", "wake_mode": "working"},
            "retired": {"conversation_id": workers[2].0, "role": "worker", "desired_state": "KILLED", "phase": "KILLED"},
        }}),
    );
    // shard-1 is parked and retired is killed; shard-2 keeps the batch at work.
    let calls = ids(&["call_batch", "call_retired"]);
    assert_eq!(children_at_work(root, ROOT, &calls), ["call_batch"]);
    let batch = find_record(root, ROOT, "call_batch", None, &launch("", "")).unwrap();
    assert_eq!(
        batch.children,
        vec![
            (
                workers[0].0.to_owned(),
                launch("@shard-1", "Inspect shard\n\nFirst shard")
            ),
            (
                workers[1].0.to_owned(),
                launch("@shard-2", "Inspect shard\n\nSecond shard")
            ),
        ]
    );
}

#[test]
fn records_prove_nothing_without_a_native_root_id() {
    let profile = tempfile::tempdir().unwrap();
    detached_child(profile.path(), CHILD, CALL, ROLE, "SUBAGENT_STATE_ALIVE");
    assert!(children_at_work(profile.path(), "../escape", &ids(&[CALL])).is_empty());
    assert!(find_record(profile.path(), "../escape", CALL, None, &launch("", "")).is_none());
}
