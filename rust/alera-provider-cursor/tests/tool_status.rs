use alera_provider_cursor::{CursorProvider, CursorProviderConfig};
use alera_provider_protocol::{EventKind, Provider, ProviderEvent, SessionStartInput, TurnInput};
use cursor_agent_sdk::{encode_connect_frame, CursorClient, MockBridgeTransport};
use serde_json::{json, Value};

fn completed(call: &str, tool: Value) -> Vec<u8> {
    encode_connect_frame(&json!({
        "interactionUpdate": {
            "type": "tool-call-completed",
            "update": { "callId": call, "toolCall": tool }
        }
    }))
    .unwrap()
}

async fn tool_events(frames: Vec<Vec<u8>>) -> Vec<ProviderEvent> {
    let mock = MockBridgeTransport::default();
    mock.push_unary(Ok(json!({"message":"pong"})));
    mock.push_unary(Ok(
        json!({"bridgeVersion":"1.0.35","protocolVersion":"sdk.v1"}),
    ));
    mock.push_unary(Ok(json!({"agentId":"agent-1"})));
    let mut frames = frames;
    frames.push(encode_connect_frame(&json!({"result":{"status":"finished"}})).unwrap());
    mock.push_stream(frames);
    let client = CursorClient::with_transport(mock, "token").unwrap();
    let mut provider = CursorProvider::new(client, CursorProviderConfig::default());
    provider
        .start_session(SessionStartInput::new("thread"))
        .await
        .unwrap();
    provider.next_event().await.unwrap();
    provider
        .send_turn(TurnInput::text("thread", "run it"))
        .await
        .unwrap();
    provider.next_event().await.unwrap();
    let mut events = Vec::new();
    loop {
        let event = provider.next_event().await.unwrap().unwrap();
        if event.kind == EventKind::TurnCompleted {
            return events;
        }
        events.push(event);
    }
}

#[tokio::test]
async fn tool_results_settle_with_their_real_outcome() {
    let shell = |code: i64| {
        json!({ "type": "shell", "args": { "command": "vp test" },
                "result": { "status": "success", "value": { "exitCode": code, "stderr": "" } } })
    };
    let events = tool_events(vec![
        completed("shell-fail", shell(1)),
        completed("shell-ok", shell(0)),
        completed(
            "mcp-error",
            json!({ "type": "mcp", "args": { "providerIdentifier": "docs", "toolName": "search" },
                    "result": { "status": "success", "value": { "isError": true } } }),
        ),
        completed(
            "read-error",
            json!({ "type": "read", "args": { "path": "x" },
                    "result": { "status": "error", "error": "missing" } }),
        ),
    ])
    .await;
    let statuses: Vec<&str> = events
        .iter()
        .map(|event| event.payload["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["failed", "completed", "failed", "failed"]);
    assert!(events
        .iter()
        .all(|event| event.kind == EventKind::ItemCompleted));
}
