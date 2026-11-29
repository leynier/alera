//! Which child turns open a follow-up after the task settled: Monitor lines,
//! `/compact` and `/goal` do not; work resumed after the parent's Stop does,
//! and the parent's next turn hears what its Stop stopped.

use std::time::Duration;

use alera_core::runtime::ChatOrchestrationTaskStatus as Status;
use alera_provider_protocol::EventKind;
use serde_json::json;

use super::continuation_fixture::{delegated, followup_of, task};
use super::test_support::{human, wait_idle, TestHarness};

/// Asserts the child's newest task is still `task_id` after a while.
async fn opens_no_followup(harness: &TestHarness, child: &str, task_id: &str) {
    tokio::time::sleep(Duration::from_millis(400)).await;
    let latest = harness
        .store
        .latest_chat_orchestration_task_for_child(child)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(latest.task_id, task_id, "{latest:?}");
}

#[tokio::test]
async fn a_monitor_line_after_settle_opens_no_followup() {
    let harness = TestHarness::new().await;
    harness.start_wake_pump();
    let held = delegated(&harness).await;
    held.control.complete(1, "First result.");
    harness.task_status(&held.task, Status::Completed).await;
    held.control.event(
        EventKind::TurnStarted,
        2,
        json!({"agentStarted": {"origin": "monitorEvent"}}),
    );
    held.control.complete(2, "The build printed a warning.");
    opens_no_followup(&harness, &held.child, &held.task).await;
    harness.finish().await;
}

#[tokio::test]
async fn compacting_or_setting_a_goal_on_the_child_opens_no_followup() {
    let harness = TestHarness::new().await;
    harness.start_wake_pump();
    let held = delegated(&harness).await;
    held.control.complete(1, "First result.");
    harness.task_status(&held.task, Status::Completed).await;
    harness.send_human(&held.child, "compact", "/compact").await;
    held.control.wait_turns(2).await;
    held.control.complete(2, "Compacted.");
    opens_no_followup(&harness, &held.child, &held.task).await;
    wait_idle(&harness, &held.child).await;
    harness
        .send_human(&held.child, "goal", "/goal ship the parser")
        .await;
    held.control.wait_turns(3).await;
    opens_no_followup(&harness, &held.child, &held.task).await;
    harness.finish().await;
}

#[tokio::test]
async fn work_resumed_after_the_parents_stop_opens_a_followup_and_the_stop_is_noted() {
    let harness = TestHarness::new().await;
    harness.start_wake_pump();
    let held = delegated(&harness).await;
    harness
        .service
        .handle(
            "interrupt",
            &json!({"requestId": "stop-parent", "chatId": held.parent}),
            &human("desktop"),
        )
        .await
        .unwrap();
    harness.task_status(&held.task, Status::Cancelled).await;

    harness
        .send_human(&held.child, "resume", "Finish it anyway.")
        .await;
    let followup = followup_of(&harness, &held.child, &held.task).await;
    let options = followup.launch_options.clone().unwrap();
    assert!(options.get("parentStopped").is_none(), "{options}");
    held.control.wait_turns(2).await;
    held.control.complete(2, "Finished after the stop.");
    harness
        .task_status(&followup.task_id, Status::Completed)
        .await;
    assert_eq!(
        task(&harness, &followup.task_id)
            .await
            .result_text
            .as_deref(),
        Some("Finished after the stop.")
    );

    // The parent's next turn hears which tasks its Stop stopped.
    let parent_control = harness.control(&held.parent).await;
    parent_control.wait_turns(1).await;
    let first = parent_control.turns.lock().unwrap()[0].input.clone();
    assert!(
        first.starts_with("Note: Stop on this chat also stopped these delegated tasks"),
        "{first}"
    );
    assert!(first.contains(&format!("(id {})", held.task)), "{first}");
    harness.finish().await;
}
