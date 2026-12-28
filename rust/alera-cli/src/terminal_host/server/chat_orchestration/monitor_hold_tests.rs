//! What holds a task open, or holds its question back, without a change of
//! its child wakes its monitor too.

use std::time::Duration;

use alera_core::runtime::ChatOrchestrationTaskStatus as Status;
use alera_provider_protocol::EventKind;
use serde_json::json;

use super::continuation_fixture::{delegated, stays_running, task};
use super::delegation_tests::delegate_payload;
use super::monitor_fixture::*;
use super::test_support::{human, wait_idle, TEST_DEADLINE};

#[tokio::test]
async fn a_question_held_back_by_a_bounded_wait_reaches_the_parent_when_the_wait_ends() {
    let (harness, _) = harness(NO_RECHECK).await;
    let parent = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&parent, "busy", "Keep working.").await;
    let agent = harness.agent(&parent).await;
    let mut payload = delegate_payload("wait", json!({"workspace": {"workspaceId": "ws-a"}}));
    payload["mode"] = json!("wait");
    payload["waitSeconds"] = json!(50);
    payload["notify"] = json!("always");
    let service = harness.service.clone();
    let waiting = tokio::spawn(async move { service.handle("delegate", &payload, &agent).await });
    let child = tokio::time::timeout(TEST_DEADLINE, async {
        loop {
            let chats = harness.runtime.list(Some("ws-a"), false).await.unwrap();
            if let Some(child) = chats.iter().find(|chat| chat["chatId"] != *parent) {
                return child["chatId"].as_str().unwrap().to_owned();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let control = harness.control(&child).await;
    control.wait_turns(1).await;
    control.request_input(1, "question");
    let answer = tokio::time::timeout(TEST_DEADLINE, waiting)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(answer["status"], "needs_input");
    let task = answer["taskId"].as_str().unwrap();
    tokio::time::timeout(TEST_DEADLINE, async {
        while woken_for(&harness, &parent).await != [task] {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the question did not reach the parent");
    harness.finish().await;
}

#[tokio::test]
async fn a_task_held_by_the_childs_own_delegation_moves_on_from_events_alone() {
    let (harness, _) = harness(NO_RECHECK).await;
    harness.start_wake_pump();
    let held = delegated(&harness).await;
    let grandchild = delegated_under(&harness, "grandchild", "ws-a", &held.child).await;
    held.control.complete(1, "Delegated further.");
    stays_running(&harness, &held.task).await;
    grandchild.control.complete(1, "Deep result.");
    harness
        .task_status(&grandchild.task, Status::Completed)
        .await;
    held.control.wait_turns(2).await;
    held.control.complete(2, "Final answer.");
    settles_once(&harness, &held, Status::Completed).await;
    assert_eq!(
        task(&harness, &held.task).await.result_text.as_deref(),
        Some("Final answer.")
    );
    harness.finish().await;
}

#[tokio::test]
async fn acknowledging_the_result_a_child_is_owed_lets_its_task_settle() {
    // Without the pump, the wake stays owed once the child was busy.
    let (harness, _) = harness(NO_RECHECK).await;
    let held = delegated(&harness).await;
    let grandchild = delegated_under(&harness, "grandchild", "ws-a", &held.child).await;
    grandchild.control.complete(1, "Deep result.");
    harness
        .task_status(&grandchild.task, Status::Completed)
        .await;
    held.control.complete(1, "Delegated further.");
    stays_running(&harness, &held.task).await;
    harness
        .service
        .handle(
            "task",
            &json!({"taskId": grandchild.task, "acknowledge": true}),
            &human("desktop"),
        )
        .await
        .unwrap();
    settles_once(&harness, &held, Status::Completed).await;
    harness.finish().await;
}

#[tokio::test]
async fn a_stop_that_drops_the_wake_a_child_is_owed_lets_its_task_settle() {
    // Without the pump, the wake stays owed once the child was busy.
    let (harness, _) = harness(NO_RECHECK).await;
    let held = delegated(&harness).await;
    let grandchild = delegated_under(&harness, "grandchild", "ws-a", &held.child).await;
    grandchild.control.complete(1, "Deep result.");
    harness
        .task_status(&grandchild.task, Status::Completed)
        .await;
    held.control.complete(1, "Delegated further.");
    stays_running(&harness, &held.task).await;
    harness
        .service
        .stop_delegated_tasks(&held.child, "desktop")
        .await
        .unwrap();
    settles_once(&harness, &held, Status::Completed).await;
    harness.finish().await;
}

#[tokio::test]
async fn a_sub_agent_the_session_does_not_show_as_work_holds_the_task_until_it_ends() {
    let (harness, _) = harness(NO_RECHECK).await;
    let held = delegated(&harness).await;
    held.control.complete(1, "Done.");
    wait_idle(&harness, &held.child).await;
    held.control.event(
        EventKind::TaskStarted,
        1,
        json!({"taskId": "late", "awaited": true}),
    );
    stays_running(&harness, &held.task).await;
    let snapshot = harness.runtime.snapshot(&held.child).await.unwrap();
    assert_eq!(snapshot["backgroundSubagentsRunning"], true);
    assert_eq!(snapshot["session"]["status"], "ready");
    held.control.event(
        EventKind::TaskCompleted,
        1,
        json!({"taskId": "late", "status": "completed"}),
    );
    settles_once(&harness, &held, Status::Completed).await;
    harness.finish().await;
}
