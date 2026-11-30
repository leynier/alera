mod support;

use alera_provider_muse::{MuseProvider, MuseProviderConfig};
use alera_provider_protocol::{EventKind, Provider, ProviderEvent, SessionStartInput};
use serde_json::{json, Value};
use support::{initialize_response, session_response, ScriptedTransport};

fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

fn retry(method: &str, attempt: u64, source: &str) -> Value {
    notification(
        method,
        json!({
            "sessionId": "muse-session", "turnId": "turn-1", "attempt": attempt,
            "nextAttempt": attempt + 1, "maxAttempts": 5, "httpStatus": 529,
            "retryDelayMs": 2500, "sourceRange": { "first": { "id": source } }
        }),
    )
}

async fn started(frames: Vec<Value>) -> MuseProvider {
    let mut script = vec![initialize_response(), session_response(2, "muse-session")];
    script.extend(frames);
    let mut provider = MuseProvider::with_transport(
        ScriptedTransport::new(script),
        MuseProviderConfig::default(),
    )
    .unwrap();
    provider.initialize().await.unwrap();
    provider
        .start_session(SessionStartInput::new("app-thread"))
        .await
        .unwrap();
    for kind in [EventKind::SessionStarted, EventKind::ThreadStarted] {
        assert_eq!(next(&mut provider).await.kind, kind);
    }
    provider
}

async fn next(provider: &mut MuseProvider) -> ProviderEvent {
    let event = provider.next_event().await.unwrap().unwrap();
    event.validate().unwrap();
    event
}

#[tokio::test]
async fn a_retry_chain_is_one_live_row_that_model_output_settles() {
    let mut provider = started(vec![
        retry("turn/modelRetryScheduled", 1, "req-1"),
        retry("turn/modelRetryScheduled", 2, "req-2"),
        notification(
            "item/started",
            json!({ "turnId": "turn-1", "item": { "itemId": "msg-1", "kind": "agentMessage" } }),
        ),
    ])
    .await;
    let opened = next(&mut provider).await;
    assert_eq!(opened.kind, EventKind::ItemStarted);
    assert_eq!(opened.item_id.as_deref(), Some("retry:req-1"));
    assert_eq!(opened.payload["itemType"], "error");
    assert_eq!(opened.payload["title"], "Provider retry");
    assert_eq!(opened.payload["providerRetry"], true);
    assert_eq!(opened.payload["data"]["maxAttempts"], 4);
    assert_eq!(
        opened.payload["detail"],
        "Model request failed (HTTP 529). Retrying in 3s."
    );
    let updated = next(&mut provider).await;
    assert_eq!(updated.kind, EventKind::ItemUpdated);
    assert_eq!(updated.item_id.as_deref(), Some("retry:req-1"));
    assert_eq!(updated.payload["data"]["attempt"], 2);
    let settled = next(&mut provider).await;
    assert_eq!(settled.kind, EventKind::ItemCompleted);
    assert_eq!(settled.payload["status"], "completed");
    assert_eq!(settled.payload["title"], "Provider recovered");
    assert_eq!(settled.payload["providerRetry"], false);
    assert_eq!(next(&mut provider).await.kind, EventKind::ItemStarted);
}

#[tokio::test]
async fn a_turn_that_ends_while_retrying_stops_the_row() {
    let mut provider = started(vec![
        notification(
            "turn/retryScheduled",
            json!({ "turnId": "turn-1", "attempt": 1, "nextAttempt": 2, "maxAttempts": 3,
                    "reason": "Overloaded", "retryDelayMs": 1000,
                    "sourceRange": { "first": { "id": "req-1" } } }),
        ),
        notification(
            "turn/completed",
            json!({ "turnId": "turn-1", "terminal": "failed", "reason": "Overloaded" }),
        ),
    ])
    .await;
    let opened = next(&mut provider).await;
    assert_eq!(opened.payload["detail"], "Overloaded. Retrying in 1s.");
    let stopped = next(&mut provider).await;
    assert_eq!(stopped.kind, EventKind::ItemCompleted);
    assert_eq!(stopped.payload["status"], "failed");
    assert_eq!(stopped.payload["title"], "Provider retry stopped");
    assert_eq!(next(&mut provider).await.kind, EventKind::TurnCompleted);
}
