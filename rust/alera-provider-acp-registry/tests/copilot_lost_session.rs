//! A lost or locked Copilot session asks the host for a new process instead
//! of failing every later prompt (T3 Code `28bfae00d4`), and a resume of one
//! reads as not resumable so the host starts a new session with the chat's
//! history.

use alera_agent_transport::MockTransport;
use alera_provider_acp_registry::{
    AcpRegistryProvider, AcpRegistryProviderConfig, AcpRegistrySource,
};
use alera_provider_protocol::{EventKind, Provider, ProviderError, SessionStartInput, TurnInput};
use serde_json::{json, Value};
use std::path::PathBuf;

fn provider(agent_id: &str, frames: Vec<Value>) -> AcpRegistryProvider<MockTransport> {
    let config = AcpRegistryProviderConfig {
        source: AcpRegistrySource::Local,
        agent_id: agent_id.into(),
        executable: Some(PathBuf::from("agent")),
        ..Default::default()
    };
    AcpRegistryProvider::with_transport(MockTransport::new(frames), config).unwrap()
}

async fn failed_turn(agent_id: &str, error: Value) -> Value {
    let mut provider = provider(
        agent_id,
        vec![
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[]}}),
            json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"copilot-session"}}),
            json!({"jsonrpc":"2.0","id":3,"error":error}),
        ],
    );
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    provider
        .send_turn(TurnInput::text("app", "Hello"))
        .await
        .unwrap();
    loop {
        let event = provider.next_event().await.unwrap().unwrap();
        if event.kind == EventKind::TurnCompleted {
            assert_eq!(event.payload["state"], "failed");
            return event.payload;
        }
    }
}

#[tokio::test]
async fn a_lost_copilot_session_asks_for_a_new_process() {
    let lost = json!({"code":-32603,"message":"Internal error","data":{"details":"Request session.send failed with message: session event delivery failed: session not found: copilot-session"}});
    let payload = failed_turn("github-copilot-cli", lost.clone()).await;
    assert_eq!(payload["restartProvider"], true);
    assert_eq!(payload["errorMessage"], "Internal error");
    let locked = json!({"code":-32603,"message":"Request session.send failed with message: session lock unavailable during is_session_generation_current: acquisition timed out"});
    assert_eq!(
        failed_turn("github-copilot-cli", locked).await["restartProvider"],
        true
    );
    let other = json!({"code":-32603,"message":"Request session.send failed with message: Session directory no longer exists"});
    assert!(failed_turn("github-copilot-cli", other).await["restartProvider"].is_null());
    // Only Copilot keeps failing until replaced.
    assert!(failed_turn("generic-agent", lost).await["restartProvider"].is_null());
}

#[tokio::test]
async fn a_lost_copilot_resume_is_not_resumable() {
    let mut provider = provider(
        "github-copilot-cli",
        vec![
            json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true},"authMethods":[]}}),
            json!({"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"Internal error","data":{"details":"session not found: copilot-session"}}}),
        ],
    );
    let mut input = SessionStartInput::new("app");
    input.resume_thread_id = Some("copilot-session".into());
    let error = provider.start_session(input).await.unwrap_err();
    assert!(
        matches!(&error, ProviderError::InvalidState(message) if message.contains("new Copilot session with this chat's history")),
        "{error}"
    );
}
