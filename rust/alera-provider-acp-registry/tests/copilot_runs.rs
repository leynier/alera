//! Copilot runs end on its root idle after foreground work, not on the
//! prompt response it holds while async shells run (T3 Code `7903b487ba`).

use alera_agent_transport::MockTransport;
use alera_provider_acp_registry::{
    AcpRegistryProvider, AcpRegistryProviderConfig, AcpRegistrySource,
};
use alera_provider_protocol::{EventKind, Provider, SessionStartInput, TurnInput};
use serde_json::{json, Value};
use std::path::PathBuf;

fn session_event(kind: &str, extra: Value) -> Value {
    let mut params = json!({"sessionId":"native","type":kind,"data":{}});
    if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
        params.extend(extra.clone());
    }
    json!({"jsonrpc":"2.0","method":"github.com/copilot/sessionEvent","params":params})
}

#[tokio::test]
async fn a_copilot_run_ends_on_its_idle_and_asks_for_the_events() {
    let transport = MockTransport::new([
        json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}),
        json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"native"}}),
        // An idle from before this prompt's work ends nothing.
        session_event("assistant.idle", json!({})),
        session_event("assistant.turn_start", json!({})),
        session_event("assistant.idle", json!({"agentId":"child"})),
        session_event("assistant.idle", json!({})),
        // The held prompt answers once the async shell exits.
        json!({"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}),
    ]);
    let config = AcpRegistryProviderConfig {
        source: AcpRegistrySource::Local,
        agent_id: "github-copilot-cli".into(),
        executable: Some(PathBuf::from("copilot")),
        ..Default::default()
    };
    let mut provider = AcpRegistryProvider::with_transport(transport, config).unwrap();
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    let initialize = &provider.inner().client().transport().writes()[0];
    assert!(
        initialize["params"]["clientCapabilities"]["_meta"]["github.com/copilot"]["events"]
            .as_array()
            .unwrap()
            .contains(&json!("assistant.idle"))
    );
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStarted
    );
    provider
        .send_turn(TurnInput::text("app", "Run the server."))
        .await
        .unwrap();
    let mut kinds = Vec::new();
    while let Some(event) = provider.next_event().await.unwrap() {
        kinds.push(event.kind.clone());
        if event.kind == EventKind::TurnCompleted {
            assert_eq!(event.payload["state"], "completed");
            break;
        }
    }
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == EventKind::TurnCompleted)
            .count(),
        1
    );
    assert_eq!(
        kinds.len(),
        6,
        "started, four events, then the end: {kinds:?}"
    );
    assert!(provider.session().unwrap().active_turn_id.is_none());
    let late = provider.next_event().await.unwrap().unwrap();
    assert_ne!(
        late.kind,
        EventKind::TurnCompleted,
        "the late response ends nothing"
    );
}
