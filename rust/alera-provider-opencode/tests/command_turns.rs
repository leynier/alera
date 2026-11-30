mod support;

use alera_provider_opencode::{
    HttpResponse, OpenCodeGeneration, OpenCodeProvider, OpenCodeProviderConfig,
};
use alera_provider_protocol::{EventKind, InterruptInput, Provider, SessionStartInput, TurnInput};
use serde_json::{json, Value};
use support::EventTransport;

fn response(value: Value) -> HttpResponse {
    HttpResponse::new(200, serde_json::to_vec(&value).unwrap())
}

/// A 2.x session whose `/review` turn has started, its command not yet
/// sent; the stream stays open once its events run out.
async fn command_turn() -> (OpenCodeProvider<EventTransport>, EventTransport) {
    let transport = EventTransport::default();
    transport.hold_open();
    transport.http.push_response(response(json!({"id":"s1"})));
    transport
        .http
        .push_response(HttpResponse::new(404, Vec::new()));
    transport.http.push_response(response(
        json!({"location":{"directory":"/work"},"data":[{"name":"review"}]}),
    ));
    let mut provider = OpenCodeProvider::new(
        transport.clone(),
        OpenCodeProviderConfig {
            generation: OpenCodeGeneration::V2,
            ..OpenCodeProviderConfig::default()
        },
    );
    provider.initialize().await.unwrap();
    provider
        .start_session(SessionStartInput::new("thread"))
        .await
        .unwrap();
    provider
        .send_turn(TurnInput::text("thread", "/review"))
        .await
        .unwrap();
    for kind in [EventKind::ThreadStarted, EventKind::TurnStarted] {
        assert_eq!(provider.next_event().await.unwrap().unwrap().kind, kind);
    }
    (provider, transport)
}

#[tokio::test(start_paused = true)]
async fn a_command_that_never_calls_the_model_ends_its_turn() {
    let (mut provider, transport) = command_turn().await;
    transport.http.push_response(response(json!({})));
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "completed");
    assert!(provider.session().unwrap().active_turn_id.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_command_that_runs_an_execution_ends_with_the_execution() {
    let (mut provider, transport) = command_turn().await;
    transport.http.push_response(response(json!({})));
    transport.push(&json!({"type":"session.execution.started","data":{"sessionID":"s1"}}));
    transport.push(&json!({"type":"session.execution.succeeded","data":{"sessionID":"s1"}}));
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStateChanged
    );
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "completed");
}

#[tokio::test(start_paused = true)]
async fn stop_does_not_wait_behind_a_command() {
    let (mut provider, transport) = command_turn().await;
    // The command never answers; the abort does.
    transport.http.push_response(response(json!(true)));
    provider
        .interrupt(InterruptInput {
            thread_id: "thread".into(),
            turn_id: None,
        })
        .await
        .unwrap();
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "interrupted");
}
