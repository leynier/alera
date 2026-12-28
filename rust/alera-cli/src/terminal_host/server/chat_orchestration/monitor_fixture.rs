//! Harnesses whose monitors read their child only when woken, or after a
//! short recheck, and what a settled task owes its parent.

use std::sync::Arc;
use std::time::Duration;

use alera_core::runtime::ChatOrchestrationTaskStatus as Status;
use alera_provider_protocol::EventKind;
use serde_json::{json, Value};

use super::continuation_fixture::{task, Delegated};
use super::delegation_tests::delegate_payload;
use super::mock_provider::MockProviderControl;
use super::paused_runtime_fixture::{CommandGate, PausedChatRuntime};
use super::test_support::{human, TestHarness, TEST_DEADLINE};

/// Longer than any test: only an event makes a monitor read its child.
pub(super) const NO_RECHECK: Duration = Duration::from_secs(3600);
pub(super) const SHORT_RECHECK: Duration = Duration::from_millis(300);

/// Makes the monitors of `harness` recheck after `recheck`, and counts what
/// they read.
pub(super) fn observe(
    harness: TestHarness,
    recheck: Duration,
) -> (TestHarness, Arc<PausedChatRuntime>) {
    let gate = CommandGate::for_operation(None, "unused", "unused");
    observe_through(harness, recheck, gate)
}

pub(super) fn observe_through(
    mut harness: TestHarness,
    recheck: Duration,
    gate: Arc<CommandGate>,
) -> (TestHarness, Arc<PausedChatRuntime>) {
    let observed = PausedChatRuntime::new(harness.service.runtime.clone(), gate);
    harness.service = harness
        .service
        .clone()
        .with_runtime(observed.clone())
        .with_task_recheck(recheck);
    (harness, observed)
}

pub(super) async fn harness(recheck: Duration) -> (TestHarness, Arc<PausedChatRuntime>) {
    observe(TestHarness::new().await, recheck)
}

/// A person delegates to a new child in `workspace` under `parent`, which
/// the task wakes.
pub(super) async fn delegated_under(
    harness: &TestHarness,
    id: &str,
    workspace: &str,
    parent: &str,
) -> Delegated {
    let mut payload = delegate_payload(id, json!({"workspace": {"workspaceId": workspace}}));
    payload["notify"] = json!("always");
    payload["parentChatId"] = json!(parent);
    let response = harness
        .service
        .handle("delegate", &payload, &human("desktop"))
        .await
        .unwrap();
    let child = response["childChatId"].as_str().unwrap().to_owned();
    let control = harness.control(&child).await;
    control.wait_turns(1).await;
    Delegated {
        parent: parent.to_owned(),
        task: response["taskId"].as_str().unwrap().to_owned(),
        child,
        control,
    }
}

pub(super) async fn delegated_in(harness: &TestHarness, id: &str, workspace: &str) -> Delegated {
    let parent = harness.create_chat("ws-a", "auto").await;
    delegated_under(harness, id, workspace, &parent).await
}

/// Waits until the monitor recorded the task's turn.
pub(super) async fn linked(harness: &TestHarness, task_id: &str) {
    tokio::time::timeout(TEST_DEADLINE, async {
        while task(harness, task_id).await.child_turn_id.is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the monitor did not link the turn");
}

/// The task ids of every wake message `parent` received, in order.
pub(super) async fn woken_for(harness: &TestHarness, parent: &str) -> Vec<String> {
    let snapshot = harness.runtime.snapshot(parent).await.unwrap();
    let ids = |origin: &Value| -> Vec<String> {
        serde_json::from_value(origin["taskIds"].clone()).unwrap()
    };
    let items = snapshot["items"].as_array().unwrap().iter();
    let queue = snapshot["queue"].as_array().unwrap().iter();
    items
        .map(|item| &item["normalized"]["origin"])
        .chain(queue.map(|entry| &entry["origin"]))
        .filter(|origin| origin["kind"] == "orchestrationWake")
        .flat_map(ids)
        .collect()
}

/// Waits for `status`, then checks the parent hears of it once.
pub(super) async fn settles_once(harness: &TestHarness, held: &Delegated, status: Status) {
    harness.task_status(&held.task, status).await;
    let settled = task(harness, &held.task).await;
    tokio::time::timeout(TEST_DEADLINE, async {
        while woken_for(harness, &held.parent).await.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the parent was not woken");
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(woken_for(harness, &held.parent).await, [held.task.as_str()]);
    let later = task(harness, &held.task).await;
    assert_eq!((later.status, later.revision), (status, settled.revision));
}

pub(super) async fn answer(harness: &TestHarness, child: &str) {
    let snapshot = harness.runtime.snapshot(child).await.unwrap();
    harness
        .service
        .handle(
            "respond",
            &json!({"requestId": "answer", "chatId": child,
                "runtimeRequestId": snapshot["pendingRequests"][0]["requestId"],
                "response": {"type": "userInput", "answers": {"choice": "main"}}}),
            &human("desktop"),
        )
        .await
        .unwrap();
}

pub(super) fn stream(control: &MockProviderControl, deltas: usize) {
    for _ in 0..deltas {
        control.item_event(
            EventKind::ContentDelta,
            1,
            "answer",
            json!({"streamKind": "assistant_text", "delta": "more text "}),
        );
    }
}
