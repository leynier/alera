use alera_provider_codex::{CodexProvider, CodexProviderConfig, MockTransport};
use alera_provider_protocol::{EventKind, McpSignInCompleted, Provider, SessionStartInput};
use serde_json::{json, Value};

const AUTHORIZE: &str =
    "https://auth.example/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A4567%2Fcallback&state=s";

fn initialize() -> Value {
    json!({ "id": 1, "result": { "codexHome": "/tmp/codex", "userAgent": "test" } })
}

fn thread() -> Value {
    json!({ "id": 2, "result": { "thread": { "id": "native" } } })
}

async fn started(frames: impl IntoIterator<Item = Value>) -> CodexProvider<MockTransport> {
    let frames = [initialize(), thread()].into_iter().chain(frames);
    let mut provider =
        CodexProvider::new(MockTransport::new(frames), CodexProviderConfig::default());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    let commands = provider.next_event().await.unwrap().unwrap();
    assert_eq!(commands.kind, EventKind::SessionCommandsUpdated);
    provider
}

#[tokio::test]
async fn a_sign_in_starts_codex_login_for_the_session_thread() {
    let mut provider = started([
        json!({ "id": 3, "result": { "data": [{ "name": "docs", "runtimeStatus": "needsAuth" }] } }),
        json!({ "id": 4, "result": { "authorizationUrl": AUTHORIZE } }),
    ])
    .await;

    let start = provider.start_mcp_sign_in("docs").await.unwrap();

    assert_eq!(start.authorization_url.as_deref(), Some(AUTHORIZE));
    let writes = provider.transport().writes();
    assert_eq!(
        writes[3],
        json!({
            "id": 3,
            "method": "mcpServerStatus/list",
            "params": { "serverName": "docs", "threadId": "native", "detail": "toolsAndAuthOnly" },
        })
    );
    assert_eq!(
        writes[4],
        json!({
            "id": 4,
            "method": "mcpServer/oauth/login",
            "params": { "name": "docs", "threadId": "native" },
        })
    );
}

#[tokio::test]
async fn a_server_already_connected_needs_no_sign_in() {
    let mut provider = started([json!({
        "id": 3,
        "result": { "data": [{ "name": "docs", "runtimeStatus": "connected" }] },
    })])
    .await;

    let start = provider.start_mcp_sign_in("docs").await.unwrap();

    assert_eq!(start.authorization_url, None);
    assert_eq!(provider.transport().writes().len(), 4);
}

#[tokio::test]
async fn a_codex_without_the_status_list_still_signs_in() {
    let mut provider = started([
        json!({ "id": 3, "error": { "code": -32601, "message": "unknown method" } }),
        json!({ "id": 4, "result": { "authorizationUrl": AUTHORIZE } }),
    ])
    .await;

    let start = provider.start_mcp_sign_in("docs").await.unwrap();

    assert_eq!(start.authorization_url.as_deref(), Some(AUTHORIZE));
}

#[tokio::test]
async fn a_login_without_a_url_is_a_protocol_error() {
    let mut provider = started([
        json!({ "id": 3, "result": { "data": [] } }),
        json!({ "id": 4, "result": {} }),
    ])
    .await;

    assert!(provider.start_mcp_sign_in("docs").await.is_err());
}

#[tokio::test]
async fn an_invalid_server_name_is_refused_before_codex_hears_of_it() {
    let mut provider = started([]).await;

    assert!(provider.start_mcp_sign_in(" ").await.is_err());
    assert_eq!(provider.transport().writes().len(), 3);
}

#[tokio::test]
async fn the_login_outcome_is_reported_as_mcp_oauth_completed() {
    let mut provider = started([json!({
        "method": "mcpServer/oauthLogin/completed",
        "params": { "name": "docs", "success": false, "error": "denied", "threadId": "native" },
    })])
    .await;

    let event = provider.next_event().await.unwrap().unwrap();

    assert_eq!(event.kind, EventKind::McpOauthCompleted);
    let completed = McpSignInCompleted::from_payload(&event.payload).unwrap();
    assert_eq!(completed.name, "docs");
    assert!(!completed.success);
    assert_eq!(completed.error.as_deref(), Some("denied"));
}
