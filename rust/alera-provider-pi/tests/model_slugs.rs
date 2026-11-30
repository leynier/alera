use alera_agent_transport::MockTransport;
use alera_provider_pi::{PiProvider, PiProviderConfig};
use alera_provider_protocol::{Provider, SessionStartInput};
use serde_json::{json, Value};

fn response(id: &str, command: &str, data: Value) -> Value {
    json!({ "type": "response", "id": id, "command": command, "success": true, "data": data })
}

#[tokio::test]
async fn a_provider_id_with_a_slash_selects_the_model_pi_reports() {
    let state = json!({ "sessionFile": "/tmp/pi/session.jsonl", "isStreaming": false });
    let models = json!({ "models": [
        { "provider": "lmstudio/local", "id": "qwen3", "name": "Qwen 3" }
    ] });
    let script = vec![
        response("alera-pi-1", "get_state", state),
        response("alera-pi-2", "get_available_models", models),
        response("alera-pi-3", "set_model", json!({})),
    ];
    let mut provider = PiProvider::new(MockTransport::new(script), PiProviderConfig::default());
    let mut input = SessionStartInput::new("thread");
    input.model = Some("lmstudio/local/qwen3".into());
    provider.start_session(input).await.unwrap();
    let set_model = provider
        .transport()
        .writes()
        .iter()
        .find(|write| write["type"] == "set_model")
        .cloned()
        .unwrap();
    assert_eq!(set_model["provider"], "lmstudio/local");
    assert_eq!(set_model["modelId"], "qwen3");
}
