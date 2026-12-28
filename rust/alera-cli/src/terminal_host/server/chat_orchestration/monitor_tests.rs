//! A task's monitor settles it from the child's events, reads the child only
//! then, and still settles it from the recheck when no event arrives. Every
//! task settles once and wakes its parent once.

use std::sync::atomic::Ordering;
use std::time::Duration;

use alera_core::runtime::{ChatOrchestrationTaskStatus as Status, RuntimeStore};
use alera_provider_protocol::EventKind;
use serde_json::json;
use tokio::sync::broadcast;

use crate::terminal_host::server::agent_chat_runtime::commands::ChatOp;

use super::continuation_fixture::{delegated, stays_running, task};
use super::monitor_fixture::*;
use super::paused_runtime_fixture::{CommandGate, CHILD_TURN};
use super::test_support::{add_workspace, human, wait_idle, TestHarness, TEST_DEADLINE};

#[tokio::test]
async fn events_alone_carry_a_task_through_a_question_to_its_result() {
    let (harness, _) = harness(NO_RECHECK).await;
    let held = delegated(&harness).await;
    held.control.request_input(1, "question");
    harness.task_status(&held.task, Status::NeedsInput).await;
    answer(&harness, &held.child).await;
    harness.task_status(&held.task, Status::Running).await;
    stream(&held.control, 20);
    held.control.complete(1, "Done.");
    settles_once(&harness, &held, Status::Completed).await;
    assert_eq!(
        task(&harness, &held.task).await.result_text.as_deref(),
        Some("Done.")
    );
    harness.finish().await;
}

#[tokio::test]
async fn events_alone_settle_a_failed_an_interrupted_and_a_cancelled_child() {
    let (harness, _) = harness(NO_RECHECK).await;
    let failed = delegated_in(&harness, "failed", "ws-a").await;
    failed.control.event(
        EventKind::TurnCompleted,
        1,
        json!({"state": "failed", "errorMessage": "No credit."}),
    );
    settles_once(&harness, &failed, Status::Failed).await;
    assert_eq!(
        task(&harness, &failed.task).await.error.as_deref(),
        Some("No credit.")
    );

    let interrupted = delegated_in(&harness, "interrupted", "ws-a").await;
    harness
        .runtime
        .command(
            &interrupted.child,
            ChatOp::Interrupt { turn_id: None },
            human("desktop").ctx,
            None,
        )
        .await
        .unwrap();
    settles_once(&harness, &interrupted, Status::Interrupted).await;

    let cancelled = delegated_in(&harness, "cancelled", "ws-a").await;
    harness
        .service
        .handle(
            "cancel",
            &json!({"requestId": "cancel", "taskId": cancelled.task}),
            &human("desktop"),
        )
        .await
        .unwrap();
    settles_once(&harness, &cancelled, Status::Cancelled).await;
    harness.finish().await;
}

#[tokio::test]
async fn a_turn_that_fails_between_two_reads_keeps_its_error() {
    let gate = CommandGate::for_operation(None, "runtime", CHILD_TURN);
    let (harness, _) = observe_through(TestHarness::new().await, NO_RECHECK, gate.clone());
    let held = delegated(&harness).await;
    // The monitor holds a snapshot of the running turn.
    tokio::time::timeout(TEST_DEADLINE, gate.arrived.notified())
        .await
        .unwrap();
    held.control.event(
        EventKind::TurnCompleted,
        1,
        json!({"state": "failed", "errorMessage": "No credit."}),
    );
    wait_idle(&harness, &held.child).await;
    gate.release.notify_one();
    settles_once(&harness, &held, Status::Failed).await;
    assert_eq!(
        task(&harness, &held.task).await.error.as_deref(),
        Some("No credit.")
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_waiting_task_does_not_read_its_child_for_streamed_text() {
    let (harness, observed) = harness(NO_RECHECK).await;
    let held = delegated(&harness).await;
    held.control.item_event(
        EventKind::ItemStarted,
        1,
        "answer",
        json!({"itemType": "assistant_message", "status": "inProgress"}),
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let reads = observed.snapshot_calls.load(Ordering::Acquire);
    let cursor = harness.runtime.snapshot(&held.child).await.unwrap()["cursor"].clone();
    stream(&held.control, 200);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let snapshot = harness.runtime.snapshot(&held.child).await.unwrap();
    assert!(snapshot["cursor"].as_i64() > cursor.as_i64());
    assert_eq!(observed.snapshot_calls.load(Ordering::Acquire), reads);
    held.control.complete(1, "Done.");
    settles_once(&harness, &held, Status::Completed).await;
    // Start and end of the quiet, the wake's own reads of the parent, and a
    // few changes of the child: far from one read each 100 ms.
    let settling = observed.snapshot_calls.load(Ordering::Acquire) - reads;
    assert!(settling <= 8, "{settling} reads to settle one task");
    harness.finish().await;
}

#[tokio::test]
async fn a_lost_event_is_found_by_the_recheck_and_a_closed_stream_does_not_spin() {
    for closed in [false, true] {
        let (harness, observed) = harness(SHORT_RECHECK).await;
        *observed.feed.lock().unwrap() = Some(broadcast::channel(1).0);
        let held = delegated(&harness).await;
        if closed {
            *observed.feed.lock().unwrap() = None;
        }
        tokio::time::sleep(Duration::from_millis(400)).await;
        let reads = observed.snapshot_calls.load(Ordering::Acquire);
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let idle = observed.snapshot_calls.load(Ordering::Acquire) - reads;
        assert!((1..=5).contains(&idle), "{idle} reads in four rechecks");
        held.control.complete(1, "Done.");
        settles_once(&harness, &held, Status::Completed).await;
        harness.finish().await;
    }
}

#[tokio::test]
async fn a_child_removed_with_its_workspace_fails_its_task_once() {
    let (harness, _) = harness(SHORT_RECHECK).await;
    add_workspace(&harness.store, "ws-c", "project-c", "local").await;
    let held = delegated_in(&harness, "removed", "ws-c").await;
    harness.store.remove_workspace("ws-c", true).await.unwrap();
    settles_once(&harness, &held, Status::Failed).await;
    assert_eq!(
        task(&harness, &held.task).await.error_code.as_deref(),
        Some("childUnavailable")
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_turn_another_process_ended_in_the_store_settles_the_task_once() {
    let (harness, _) = harness(SHORT_RECHECK).await;
    let held = delegated(&harness).await;
    let other_process = RuntimeStore::open(harness.directory.path()).await.unwrap();
    sqlx::query(
        "UPDATE agentChatTurns SET status = 'completed', \
         turnJson = json_set(turnJson, '$.status', 'completed') WHERE chatId = ?",
    )
    .bind(&held.child)
    .execute(other_process.pool())
    .await
    .unwrap();
    settles_once(&harness, &held, Status::Completed).await;
    other_process.pool().close().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_task_resumed_after_a_restart_settles_from_events_alone() {
    let harness = TestHarness::new().await;
    let mut held = delegated(&harness).await;
    held.control.request_input(1, "question");
    harness.task_status(&held.task, Status::NeedsInput).await;

    let (harness, _) = observe(harness.restart().await, NO_RECHECK);
    harness.runtime.recover_after_restart().await.unwrap();
    let recovery = harness.store.recover_chat_orchestration().await.unwrap();
    // A second resume must not start a second monitor.
    for _ in 0..2 {
        harness
            .service
            .resume_task_monitors(&recovery.awaiting_answer);
    }
    // The person answers in the child chat itself.
    let snapshot = harness.runtime.snapshot(&held.child).await.unwrap();
    harness
        .runtime
        .command(
            &held.child,
            ChatOp::Respond {
                runtime_request_id: snapshot["pendingRequests"][0]["requestId"]
                    .as_str()
                    .unwrap()
                    .into(),
                response: json!({"type": "userInput", "answers": {"choice": "main"}}),
            },
            human("desktop").ctx,
            None,
        )
        .await
        .unwrap();
    held.control = harness.control(&held.child).await;
    held.control.wait_turns(1).await;
    held.control.complete(1, "Deployed.");
    settles_once(&harness, &held, Status::Completed).await;
    harness.finish().await;
}

#[tokio::test]
async fn a_remote_child_settles_from_relayed_events_and_after_a_lost_link() {
    let (harness, _) = harness(NO_RECHECK).await;
    let relayed = delegated_in(&harness, "relayed", "ws-b").await;
    relayed.control.complete(1, "Done remotely.");
    settles_once(&harness, &relayed, Status::Completed).await;

    let cut_off = delegated_in(&harness, "cut-off", "ws-b").await;
    linked(&harness, &cut_off.task).await;
    harness.satellites.unlink();
    cut_off.control.complete(1, "Done while the link was down.");
    stays_running(&harness, &cut_off.task).await;
    harness.satellites.relink("ws-b");
    settles_once(&harness, &cut_off, Status::Completed).await;
    assert_eq!(
        task(&harness, &cut_off.task).await.result_text.as_deref(),
        Some("Done while the link was down.")
    );
    harness.finish().await;
}

#[tokio::test]
async fn an_unreachable_remote_child_is_retried_until_its_host_answers() {
    let (harness, _) = harness(SHORT_RECHECK).await;
    let held = delegated_in(&harness, "remote", "ws-b").await;
    linked(&harness, &held.task).await;
    harness.satellites.unlink();
    held.control.complete(1, "Done.");
    stays_running(&harness, &held.task).await;
    harness.satellites.relink("ws-b");
    settles_once(&harness, &held, Status::Completed).await;
    harness.finish().await;
}

#[tokio::test]
async fn fifty_open_tasks_each_settle_once_and_reach_the_parent_once() {
    let (harness, _) = harness(NO_RECHECK).await;
    harness.start_wake_pump();
    let parent = harness.create_chat("ws-a", "auto").await;
    let mut open = Vec::new();
    for index in 0..50 {
        open.push(delegated_under(&harness, &format!("open-{index}"), "ws-a", &parent).await);
    }
    for held in &open {
        held.control.complete(1, "Done.");
    }
    // The parent answers each wake, so the next cohort can reach it.
    let parent_control = harness.control(&parent).await;
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut answered = 0;
        while woken_for(&harness, &parent).await.len() < open.len() {
            let turns = parent_control.turns.lock().unwrap().len();
            if turns > answered {
                answered += 1;
                parent_control.complete(answered, "Noted.");
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the parent did not hear of every task");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut woken = woken_for(&harness, &parent).await;
    woken.sort();
    let mut expected: Vec<String> = open.iter().map(|held| held.task.clone()).collect();
    expected.sort();
    assert_eq!(woken, expected);
    for held in &open {
        assert_eq!(task(&harness, &held.task).await.status, Status::Completed);
    }
    harness.finish().await;
}
