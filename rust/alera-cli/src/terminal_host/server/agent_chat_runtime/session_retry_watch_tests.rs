//! A turn that keeps retrying for the whole retry budget is stopped and
//! ends failed; any other progress closes the window.

use std::time::Duration;

use alera_provider_protocol::EventKind;
use serde_json::{json, Value};

use super::super::session_stop::StopTiming;
use super::super::AgentChatRuntime;
use super::fixture::*;

fn budget(retry_budget: Duration) -> StopTiming {
    StopTiming {
        retry_budget,
        ..StopTiming::default()
    }
}

fn retry() -> Value {
    json!({"message": "stream disconnected, retrying", "providerRetry": true})
}

async fn last_turn(runtime: &AgentChatRuntime, chat: &str) -> Value {
    let snapshot = runtime.snapshot(chat).await.unwrap();
    snapshot["turns"]
        .as_array()
        .unwrap()
        .last()
        .cloned()
        .unwrap()
}

#[tokio::test]
async fn a_turn_stuck_in_retries_fails_once_the_budget_runs_out() {
    let (harness, runtime, factory) = fixture_timed(budget(Duration::from_millis(150))).await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Long task").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeError, 1, retry());
    tokio::time::sleep(Duration::from_millis(60)).await;
    // Later attempts keep the first retry's window.
    control.event(EventKind::RuntimeError, 1, retry());

    tokio::time::timeout(Duration::from_secs(5), async {
        while last_turn(&runtime, &chat).await["status"] == "running" {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the stuck turn never ended");
    let turn = last_turn(&runtime, &chat).await;
    assert_eq!(turn["status"], "failed");
    assert_eq!(turn["reason"], "providerRetryStalled");
    assert!(turn["errorMessage"]
        .as_str()
        .unwrap()
        .contains("kept retrying for 10 minutes"));
    assert_eq!(control.interrupts.lock().unwrap().len(), 1);
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn progress_after_a_retry_keeps_the_turn_running() {
    let (harness, runtime, factory) = fixture_timed(budget(Duration::from_millis(100))).await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Long task").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeError, 1, retry());
    control.item_event(
        EventKind::ItemStarted,
        1,
        "reply",
        json!({"itemType": "assistant_message", "status": "inProgress"}),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(last_turn(&runtime, &chat).await["status"], "running");
    assert!(control.interrupts.lock().unwrap().is_empty());
    runtime.shutdown().await;
    harness.finish().await;
}
