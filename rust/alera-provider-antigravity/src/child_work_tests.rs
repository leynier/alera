//! A followed sub-agent's lifetime, after T3 Code's
//! `AntigravityAdapterV2.test.ts` subagent cases.

use crate::child_testkit::*;
use crate::child_work::ChildWork;
use alera_provider_protocol::{EventKind, ProviderEvent, ProviderKind};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const THREAD: &str = "app-thread";

fn work(profile: &std::path::Path) -> ChildWork {
    ChildWork::new(
        Some(profile.to_owned()),
        ProviderKind::Other("antigravity".into()),
        "agy".into(),
    )
}

fn event(kind: EventKind, payload: Value) -> ProviderEvent {
    let mut event = ProviderEvent::new(
        ProviderKind::Other("antigravity".into()),
        "agy",
        THREAD,
        kind,
        payload,
        None,
    );
    event.turn_id = Some("turn-1".into());
    event
}

fn task(kind: EventKind, status: &str) -> ProviderEvent {
    event(
        kind,
        json!({"taskId": CALL, "description": ROLE, "prompt": PROMPT, "status": status,
            "nativeTask": {"nativeTaskId": CALL, "nativeToolCallId": CALL, "childNativeThreadIds": []}}),
    )
}

fn turn_completed(state: &str) -> ProviderEvent {
    event(EventKind::TurnCompleted, json!({"state": state}))
}

fn later() -> Instant {
    Instant::now() + Duration::from_secs(30)
}

/// A sub-agent whose launching call ended, its child still at work.
fn launched(profile: &std::path::Path) -> ChildWork {
    detached_child(profile, CHILD, CALL, ROLE, "SUBAGENT_STATE_ALIVE");
    write_transcript(profile, CHILD, &transcript_lines());
    let mut work = work(profile);
    let (keep, _) = work.observe(&task(EventKind::TaskStarted, "running"), ROOT);
    assert!(keep);
    let (keep, follow) = work.observe(&task(EventKind::TaskCompleted, "completed"), ROOT);
    assert!(!keep, "the call's end does not end the child");
    assert!(follow.is_empty());
    work
}

#[test]
fn a_child_transcript_shows_under_the_call_that_launched_it() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = launched(profile.path());
    assert!(work.working());
    let events = work.tick(ROOT, THREAD, later());
    let items: Vec<(&EventKind, &str, &Value)> = events
        .iter()
        .map(|e| (&e.kind, e.item_id.as_deref().unwrap(), &e.payload))
        .collect();
    let ids: Vec<&str> = items.iter().map(|(_, id, _)| *id).collect();
    assert_eq!(
        ids,
        [
            format!("{CHILD}:step:1:thinking"),
            format!("{CHILD}:step:1:tool:0"),
            format!("{CHILD}:step:3:assistant"),
        ]
    );
    for (kind, _, payload) in &items {
        assert_eq!(**kind, EventKind::ItemCompleted);
        assert_eq!(payload["parentToolUseId"], CALL);
        assert_eq!(payload["subagentThreadId"], CHILD);
    }
    assert_eq!(
        items[1].2["data"]["rawOutput"],
        "2: MAGIC_TOKEN=probe-38478-ok"
    );
    assert_eq!(items[2].2["data"]["text"], "marker 4242 found");
    // A read that finds nothing new shows nothing again.
    assert!(work.tick(ROOT, THREAD, later()).is_empty());
}

#[test]
fn a_child_at_work_when_its_turn_completes_is_held_until_it_goes_idle() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = launched(profile.path());
    let (keep, follow) = work.observe(&turn_completed("completed"), ROOT);
    assert!(keep);
    let held: Vec<_> = follow
        .iter()
        .filter(|e| e.kind == EventKind::TaskStarted)
        .collect();
    assert_eq!(held.len(), 1);
    assert!(held[0].task_awaited());
    assert_eq!(held[0].payload["taskId"], CALL);
    assert!(work.working());
    idle_notice(profile.path(), CHILD);
    let events = work.tick(ROOT, THREAD, later());
    let done = events
        .iter()
        .find(|e| e.kind == EventKind::TaskCompleted)
        .expect("the idle child ends");
    assert_eq!(done.payload["status"], "completed");
    assert_eq!(done.payload["summary"], "marker 4242 found");
    assert_eq!(
        done.payload["nativeTask"]["childNativeThreadIds"],
        json!([CHILD])
    );
    assert!(!done.task_wakes_parent(), "agy wakes itself from its inbox");
    assert!(!work.working());
}

#[test]
fn a_killed_child_ends_when_a_reply_ends() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = launched(profile.path());
    detached_child(profile.path(), CHILD, CALL, ROLE, "SUBAGENT_STATE_KILLED");
    let usage = event(
        EventKind::Unknown("acp.session-update.usage_update".into()),
        json!({}),
    );
    let (_, follow) = work.observe(&usage, ROOT);
    assert!(follow.iter().any(|e| e.kind == EventKind::TaskCompleted));
    assert!(!work.working());
}

#[test]
fn a_failed_or_stopped_turn_stops_its_children() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = launched(profile.path());
    let (_, follow) = work.observe(&turn_completed("interrupted"), ROOT);
    let done = follow
        .iter()
        .find(|e| e.kind == EventKind::TaskCompleted)
        .unwrap();
    assert_eq!(done.payload["status"], "stopped");
    assert!(!work.working());
    assert!(work.next_tick(Instant::now()).is_none());
}

#[test]
fn stop_with_no_turn_running_settles_a_held_child_as_stopped() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = launched(profile.path());
    work.observe(&turn_completed("completed"), ROOT);
    assert!(work.stop(ROOT, THREAD, "call_other").is_none());
    let stopped = work.stop(ROOT, THREAD, CALL).unwrap();
    let done = stopped.last().unwrap();
    assert_eq!(done.kind, EventKind::TaskCompleted);
    assert_eq!(done.payload["status"], "stopped");
    assert!(!work.working());
}

#[test]
fn a_failed_call_ends_its_sub_agent_with_the_call() {
    let profile = tempfile::tempdir().unwrap();
    let mut work = work(profile.path());
    work.observe(&task(EventKind::TaskStarted, "running"), ROOT);
    let (keep, _) = work.observe(&task(EventKind::TaskCompleted, "failed"), ROOT);
    assert!(keep);
    assert!(!work.working());
}

#[test]
fn without_a_profile_nothing_is_followed() {
    let mut work = ChildWork::new(
        None,
        ProviderKind::Other("antigravity".into()),
        "agy".into(),
    );
    let (keep, follow) = work.observe(&task(EventKind::TaskCompleted, "completed"), ROOT);
    assert!(keep);
    assert!(follow.is_empty());
    assert!(!work.enabled());
}
