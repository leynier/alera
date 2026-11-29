//! What a turn carries beyond text: plan turns run in the agent's own plan
//! mode (T3 Code `17c837c522`, `5799b8af59`), and attachments travel as the
//! prompt content the agent advertises.

use alera_agent_transport::MockTransport;
use alera_provider_acp::{AcpFlavor, AcpProvider, AcpProviderConfig};
use alera_provider_protocol::{
    Attachment, InteractionMode, Provider, ProviderKind, SessionStartInput, TurnInput,
};
use serde_json::{json, Value};
use std::time::Duration;

const PLAN: &str = "https://agentclientprotocol.com/protocol/session-modes#plan";
const AGENT: &str = "https://agentclientprotocol.com/protocol/session-modes#agent";

fn initialized(prompt: Value) -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{"promptCapabilities":prompt},"authMethods":[]}})
}

fn ok(id: u64, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn provider(frames: Vec<Value>) -> AcpProvider<MockTransport> {
    AcpProvider::with_transport(
        MockTransport::new(frames),
        AcpProviderConfig {
            provider: ProviderKind::Other("acp".into()),
            provider_instance_id: "inputs".into(),
            flavor: AcpFlavor::Registry,
            request_timeout: Duration::from_millis(200),
            ..AcpProviderConfig::default()
        },
    )
}

fn turn(mode: InteractionMode) -> TurnInput {
    let mut input = TurnInput::text("app", "Plan it.");
    input.interaction_mode = mode;
    input
}

fn writes(provider: &AcpProvider<MockTransport>) -> Vec<Value> {
    provider.client().transport().writes().to_vec()
}

async fn finish(provider: &mut AcpProvider<MockTransport>) {
    loop {
        let event = provider.next_event().await.unwrap().expect("turn end");
        if event.kind == alera_provider_protocol::EventKind::TurnCompleted {
            return;
        }
    }
}

#[tokio::test]
async fn plan_turns_enter_the_agents_plan_mode_and_default_turns_leave_it() {
    let modes = json!({"currentModeId": AGENT, "availableModes": [{"id": AGENT}, {"id": PLAN}]});
    let mut provider = provider(vec![
        initialized(json!({})),
        ok(2, json!({"sessionId": "native", "modes": modes})),
        ok(3, json!({})),
        ok(4, json!({"stopReason": "end_turn"})),
        // The agent leaves plan mode on its own once the plan is approved.
        json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"native","update":{"sessionUpdate":"current_mode_update","currentModeId":AGENT}}}),
        ok(5, json!({})),
        ok(6, json!({"stopReason": "end_turn"})),
        ok(7, json!({})),
    ]);
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    let capabilities = provider.turn_input_capabilities().unwrap();
    assert!(capabilities.plan);
    assert!(!capabilities.images);

    provider
        .send_turn(turn(InteractionMode::Plan))
        .await
        .unwrap();
    finish(&mut provider).await;
    let sent = writes(&provider);
    assert_eq!(sent[2]["method"], "session/set_mode");
    assert_eq!(sent[2]["params"]["modeId"], PLAN);
    assert_eq!(sent[3]["method"], "session/prompt");

    // Followed back to the agent's mode, so a new plan turn switches again.
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        alera_provider_protocol::EventKind::ThreadMetadataUpdated
    );
    provider
        .send_turn(turn(InteractionMode::Plan))
        .await
        .unwrap();
    finish(&mut provider).await;
    let sent = writes(&provider);
    assert_eq!(sent[4]["params"]["modeId"], PLAN);

    // The default turn restores the mode the first plan turn left.
    provider
        .send_turn(turn(InteractionMode::Default))
        .await
        .unwrap();
    let sent = writes(&provider);
    assert_eq!(sent[6]["method"], "session/set_mode");
    assert_eq!(sent[6]["params"]["modeId"], AGENT);
}

#[tokio::test]
async fn sessions_without_a_plan_mode_refuse_plan_turns() {
    let mut provider = provider(vec![
        initialized(json!({})),
        ok(2, json!({"sessionId": "native"})),
    ]);
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    assert!(!provider.turn_input_capabilities().unwrap().plan);
    assert!(provider
        .send_turn(turn(InteractionMode::Plan))
        .await
        .is_err());
}

#[tokio::test]
async fn images_reach_agents_that_take_them_and_paths_reach_every_agent() {
    let dir = std::env::temp_dir().join(format!("acp-turn-inputs-{}", uuid_like()));
    std::fs::create_dir_all(&dir).unwrap();
    let image = dir.join("shot.png");
    std::fs::write(&image, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    let mut provider = provider(vec![
        initialized(json!({"image": true})),
        ok(2, json!({"sessionId": "native"})),
    ]);
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    assert!(provider.turn_input_capabilities().unwrap().images);
    let mut input = TurnInput::text("app", "Look.");
    input.attachments = vec![Attachment::LocalImage {
        path: image.clone(),
    }];
    provider.send_turn(input).await.unwrap();
    let prompt = writes(&provider).last().unwrap()["params"]["prompt"].clone();
    assert!(prompt[0]["text"]
        .as_str()
        .unwrap()
        .contains(&image.display().to_string()));
    assert_eq!(prompt[1]["type"], "image");
    assert_eq!(prompt[1]["mimeType"], "image/png");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn uuid_like() -> String {
    format!(
        "{}-{:?}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
