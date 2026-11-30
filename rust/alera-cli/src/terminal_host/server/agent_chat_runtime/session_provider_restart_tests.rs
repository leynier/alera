//! A turn that ends asking for a new provider process (a lost Copilot
//! session, a silent prompt) closes the process, and the next message
//! resumes the native session in a new one.

use alera_provider_protocol::EventKind;
use serde_json::json;

use super::fixture::*;

#[tokio::test]
async fn a_turn_that_restarts_the_provider_resumes_in_a_new_process() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Hello").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    // A message queued behind the failing turn starts the new process.
    let queued = send(&runtime, &chat, "second", "Carry on").await;
    assert_eq!(queued["delivery"], "queued");
    control.event(
        EventKind::TurnCompleted,
        1,
        json!({
            "state": "failed",
            "errorMessage": "The agent sent nothing for 15 minutes, so Alera stopped the turn and restarted the agent. Send a message to continue.",
            "error": {"code": null, "data": {"retryable": true}},
            "restartProvider": true,
        }),
    );
    let restarted = factory.inner.control_after(&chat, &control).await;
    restarted.wait_turns(1).await;
    let starts = factory.recorded.starts.lock().unwrap().clone();
    assert_eq!(starts.len(), 2);
    assert!(starts[1].resume_thread_id.is_some());
    let snapshot = runtime.snapshot(&chat).await.unwrap();
    let failed = &snapshot["turns"][0];
    assert_eq!(failed["status"], "failed");
    assert!(failed["errorMessage"]
        .as_str()
        .unwrap()
        .contains("sent nothing for 15 minutes"));
    assert!(snapshot["recovery"].is_null());
    assert_eq!(restarted.turns.lock().unwrap()[0].input, "Carry on");
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_failed_turn_without_the_flag_keeps_its_process() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Hello").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(
        EventKind::TurnCompleted,
        1,
        json!({"state": "failed", "errorMessage": "Internal error"}),
    );
    send(&runtime, &chat, "second", "Again").await;
    control.wait_turns(2).await;
    assert_eq!(factory.recorded.starts.lock().unwrap().len(), 1);
    runtime.shutdown().await;
    harness.finish().await;
}
