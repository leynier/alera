mod support;

use alera_provider_codex::{CodexProvider, CodexProviderConfig, MockTransport};
use alera_provider_protocol::{
    EventKind, Provider, ProviderError, SessionStartInput, SessionStatus, TurnInput,
};
use serde_json::{json, Value};

fn initialize_response() -> Value {
    json!({
        "id": 1,
        "result": {
            "codexHome": "/tmp/codex",
            "platformFamily": "unix",
            "platformOs": "linux",
            "userAgent": "test",
        }
    })
}

fn thread_response() -> Value {
    json!({ "id": 2, "result": { "thread": { "id": "native" } } })
}

fn config() -> CodexProviderConfig {
    CodexProviderConfig {
        instance_id: "codex-notifications".into(),
        ..CodexProviderConfig::default()
    }
}

#[tokio::test]
async fn observed_mcp_startup_notifications_preserve_context_and_allow_first_turn() {
    let frames = ["starting", "ready"].map(|status| {
        json!({
            "method": "mcpServer/startupStatus/updated",
            "params": {
                "threadId": "native",
                "name": "alera",
                "status": status,
                "error": null,
                "failureReason": null,
            }
        })
    });
    let transport = MockTransport::new([
        initialize_response(),
        frames[0].clone(),
        thread_response(),
        frames[1].clone(),
        json!({ "id": 3, "result": { "turn": { "id": "first-turn" } } }),
    ]);
    let mut provider = CodexProvider::new(transport, config());
    let session = provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    assert_eq!(session.status, SessionStatus::Ready);

    for frame in frames {
        let event = support::next_event(&mut provider).await.unwrap().unwrap();
        assert_eq!(event.kind, EventKind::McpStatusUpdated);
        assert_eq!(event.thread_id, "app");
        assert_eq!(event.payload, frame["params"]);
        assert_eq!(event.raw.as_ref().unwrap().payload, frame);
        event.validate().unwrap();
    }

    let turn = provider
        .send_turn(TurnInput::text("app", "hello"))
        .await
        .unwrap();
    assert_eq!(turn.native_turn_id.as_deref(), Some("first-turn"));
    assert_eq!(provider.transport().writes()[3]["method"], "turn/start");
}

#[tokio::test]
async fn failed_mcp_startup_preserves_server_status_and_failure_details() {
    let frame = json!({
        "method": "mcpServer/startupStatus/updated",
        "params": {
            "threadId": "native",
            "name": "alera",
            "status": "failed",
            "error": "boom",
            "failureReason": "reauthenticationRequired",
        }
    });
    let transport = MockTransport::new([initialize_response(), thread_response(), frame.clone()]);
    let mut provider = CodexProvider::new(transport, config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();

    let event = support::next_event(&mut provider).await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::McpStatusUpdated);
    assert_eq!(event.payload, frame["params"]);
    assert_eq!(event.raw.as_ref().unwrap().payload, frame);
    event.validate().unwrap();
    assert_eq!(provider.session().unwrap().status, SessionStatus::Ready);
    let notice = support::next_event(&mut provider).await.unwrap().unwrap();
    assert_eq!(notice.kind, EventKind::RuntimeWarning);
    assert_eq!(
        notice.payload["message"],
        "MCP server alera failed to start: boom"
    );
    assert_eq!(notice.payload["mcpSignIn"], json!({ "server": "alera" }));
    notice.validate().unwrap();
}

#[tokio::test]
async fn unknown_notification_with_null_error_survives_without_runtime_error_classification() {
    let frame = json!({
        "method": "future/status/updated",
        "params": {
            "threadId": "native",
            "status": "ready",
            "error": null,
            "extension": { "enabled": true },
        }
    });
    let transport = MockTransport::new([initialize_response(), thread_response(), frame.clone()]);
    let mut provider = CodexProvider::new(transport, config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();

    let event = support::next_event(&mut provider).await.unwrap().unwrap();
    assert_eq!(
        event.kind,
        EventKind::Unknown("future/status/updated".into())
    );
    assert_eq!(event.payload, frame["params"]);
    assert_eq!(event.raw.as_ref().unwrap().payload, frame);
    event.validate().unwrap();
}

#[tokio::test]
async fn explicit_and_unknown_nonnull_runtime_errors_remain_canonical() {
    let frames = [
        json!({
            "method": "error",
            "params": {
                "threadId": "native",
                "turnId": "turn-error",
                "error": { "message": "model unavailable", "codexErrorInfo": "other" },
                "willRetry": false,
            }
        }),
        json!({
            "method": "future/runtime/failed",
            "params": { "threadId": "native", "error": "provider unavailable" }
        }),
    ];
    let transport = MockTransport::new([
        initialize_response(),
        thread_response(),
        frames[0].clone(),
        frames[1].clone(),
    ]);
    let mut provider = CodexProvider::new(transport, config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();

    for (frame, expected_message) in frames
        .into_iter()
        .zip(["model unavailable", "provider unavailable"])
    {
        let event = support::next_event(&mut provider).await.unwrap().unwrap();
        assert_eq!(event.kind, EventKind::RuntimeError);
        assert_eq!(event.payload["message"], expected_message);
        assert_eq!(event.payload["detail"], frame["params"]["error"]);
        assert_eq!(event.raw.as_ref().unwrap().payload, frame);
        event.validate().unwrap();
    }
}

#[tokio::test]
async fn a_retrying_error_is_flagged_as_a_provider_retry() {
    let frame = json!({
        "method": "error",
        "params": {
            "threadId": "native",
            "turnId": "turn-error",
            "error": { "message": "stream disconnected", "codexErrorInfo": "other" },
            "willRetry": true,
        }
    });
    let transport = MockTransport::new([initialize_response(), thread_response(), frame]);
    let mut provider = CodexProvider::new(transport, config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    let event = support::next_event(&mut provider).await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::RuntimeError);
    assert_eq!(event.provider_retry(), Some(true));
    event.validate().unwrap();
}

#[tokio::test]
async fn malformed_core_runtime_messages_with_null_errors_are_still_rejected() {
    for method in ["error", "warning", "guardianWarning"] {
        let transport = MockTransport::new([
            initialize_response(),
            thread_response(),
            json!({ "method": method, "params": { "threadId": "native", "error": null } }),
        ]);
        let mut provider = CodexProvider::new(transport, config());
        provider
            .start_session(SessionStartInput::new("app"))
            .await
            .unwrap();

        assert!(matches!(
            support::next_event(&mut provider).await,
            Err(ProviderError::Protocol(message)) if message == "Codex runtime message has no message"
        ));
    }
}

async fn interrupted_turn(frames: Vec<Value>) -> Value {
    let mut incoming = vec![
        initialize_response(),
        thread_response(),
        json!({ "id": 3, "result": { "turn": { "id": "t1" } } }),
        json!({"method": "turn/started", "params": {"threadId": "native", "turn": {"id": "t1"}}}),
    ];
    incoming.extend(frames);
    let mut provider = CodexProvider::new(MockTransport::new(incoming), config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    provider
        .send_turn(TurnInput::text("app", "hello"))
        .await
        .unwrap();
    loop {
        let event = support::next_event(&mut provider).await.unwrap().unwrap();
        if event.kind == EventKind::TurnCompleted {
            event.validate().unwrap();
            return event.payload;
        }
    }
}

#[tokio::test]
async fn an_interrupted_turn_that_never_recorded_its_prompt_says_so() {
    let interrupted = |items: Value| {
        json!({"method": "turn/completed", "params": {"threadId": "native",
            "turn": {"id": "t1", "status": "interrupted", "items": items}}})
    };
    let dropped = interrupted_turn(vec![interrupted(json!([]))]).await;
    assert_eq!(dropped["promptDropped"], true);
    let recorded = interrupted_turn(vec![interrupted(
        json!([{"type": "userMessage", "id": "u1", "content": []}]),
    )])
    .await;
    assert!(recorded.get("promptDropped").is_none());
    let seen = interrupted_turn(vec![
        json!({"method": "item/completed", "params": {"threadId": "native", "turnId": "t1",
            "item": {"type": "userMessage", "id": "u1", "content": []}}}),
        interrupted(json!([])),
    ])
    .await;
    assert!(seen.get("promptDropped").is_none());
}

#[tokio::test]
async fn a_command_auto_review_denied_shows_the_rationale_as_its_output() {
    let review = json!({"method": "item/autoApprovalReview/completed", "params": {
        "threadId": "native", "turnId": "t1", "targetItemId": "cmd-1",
        "review": {"status": "denied", "rationale": " Deletes files outside the workspace. "}}});
    let declined = json!({"method": "item/completed", "params": {"threadId": "native", "turnId": "t1",
        "item": {"type": "commandExecution", "id": "cmd-1", "command": "rm -rf /", "status": "declined",
                 "aggregatedOutput": null}}});
    let transport =
        MockTransport::new([initialize_response(), thread_response(), review, declined]);
    let mut provider = CodexProvider::new(transport, config());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    let mut command = None;
    while let Some(event) = support::next_event(&mut provider).await.unwrap() {
        if event.payload["data"]["id"] == "cmd-1" {
            command = Some(event);
            break;
        }
    }
    let command = command.unwrap();
    assert_eq!(command.payload["status"], "declined");
    assert_eq!(
        command.payload["data"]["aggregatedOutput"],
        "Auto-review denied this command: Deletes files outside the workspace."
    );
}
