use std::time::Duration;

use alera_provider_protocol::{EventKind, STARTUP_PHASE_MCP};
use serde_json::{json, Value};

use crate::terminal_host::server::chat_orchestration::test_support::TestHarness;

async fn wait_for_phase(harness: &TestHarness, chat: &str, expected: Value) {
    let mut last = Value::Null;
    let reached = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            last = harness.runtime.snapshot(chat).await.unwrap()["session"]["startupPhase"].clone();
            if last == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        reached.is_ok(),
        "startupPhase stayed {last}, expected {expected}"
    );
}

#[tokio::test]
async fn the_snapshot_carries_the_reported_phase_until_the_turn_ends() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "approval-required").await;
    harness.send_human(&chat, "first", "Count the files").await;
    let control = harness.control(&chat).await;
    control.wait_turns(1).await;

    let reporter = control.startup_phase.lock().unwrap().clone();
    reporter.report(Some(STARTUP_PHASE_MCP));
    wait_for_phase(&harness, &chat, json!("mcp")).await;
    reporter.clear();
    wait_for_phase(&harness, &chat, Value::Null).await;

    reporter.report(Some(STARTUP_PHASE_MCP));
    wait_for_phase(&harness, &chat, json!("mcp")).await;
    control.event(EventKind::TurnCompleted, 1, json!({"state": "completed"}));
    wait_for_phase(&harness, &chat, Value::Null).await;
    harness.finish().await;
}
