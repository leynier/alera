mod support;

use alera_provider_opencode::OpenCodeGeneration;
use alera_provider_protocol::{EventKind, Provider};
use serde_json::{json, Value};
use support::started;

fn overflow() -> Value {
    json!({ "type": "session.error", "properties": { "sessionID": "ses_native", "error": {
        "name": "ContextOverflowError", "data": { "message": "prompt is too long" }
    } } })
}

fn idle() -> Value {
    json!({ "type": "session.idle", "properties": { "sessionID": "ses_native" } })
}

#[tokio::test]
async fn an_overflow_opencode_compacts_does_not_fail_the_turn() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::Legacy1).await;
    transport.push(&overflow());
    transport
        .push(&json!({ "type": "session.compacted", "properties": { "sessionID": "ses_native" } }));
    transport.push(&idle());
    let held = provider.next_event().await.unwrap().unwrap();
    assert_eq!(held.kind, EventKind::Unknown("session.error".into()));
    assert!(provider.session().unwrap().active_turn_id.is_some());
    let compacted = provider.next_event().await.unwrap().unwrap();
    assert_eq!(compacted.payload["itemType"], "context_compaction");
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "completed");
}

#[tokio::test]
async fn an_overflow_that_idles_uncompacted_fails_the_turn_with_its_message() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::Legacy1).await;
    transport.push(&overflow());
    transport.push(&idle());
    provider.next_event().await.unwrap();
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "failed");
    assert_eq!(ended.payload["errorMessage"], "prompt is too long");
}
