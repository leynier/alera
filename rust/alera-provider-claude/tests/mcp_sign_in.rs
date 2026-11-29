mod support;

use alera_provider_protocol::{
    mcp_sign_in_server, EventKind, McpSignInCompleted, McpSignInFailure, McpSignInFinish, Provider,
};
use serde_json::json;
use support::{initialize_response, started_provider};

const AUTHORIZE: &str =
    "https://auth.example/authorize?redirect_uri=http%3A%2F%2Flocalhost%3A4567%2Fcallback";

fn init(servers: serde_json::Value) -> serde_json::Value {
    json!({"type":"system","subtype":"init","session_id":"native-session","mcp_servers":servers})
}

fn control(request: &str, response: serde_json::Value) -> serde_json::Value {
    json!({"type":"control_response","response":{"subtype":"success","request_id":request,"response":response}})
}

#[tokio::test]
async fn init_announces_each_server_that_needs_a_sign_in_once() {
    let (mut provider, _handle) = started_provider([
        initialize_response(),
        init(json!([
            {"name": "docs", "status": "needs-auth"},
            {"name": "claude.ai Gmail", "status": "needs-auth"},
            {"name": "search", "status": "connected"},
        ])),
        init(json!([{"name": "docs", "status": "needs-auth"}])),
        json!({"type":"system","subtype":"informational","level":"warning","content":"end"}),
    ])
    .await;
    let mut servers = Vec::new();
    loop {
        let event = provider.next_event().await.unwrap().unwrap();
        if event.kind != EventKind::RuntimeWarning {
            continue;
        }
        if event.payload["message"] == "end" {
            break;
        }
        servers.extend(mcp_sign_in_server(&event.payload).map(str::to_owned));
    }
    assert_eq!(servers, ["docs"]);
}

#[tokio::test]
async fn a_sign_in_sends_mcp_authenticate_and_reports_the_server_connected() {
    let (mut provider, handle) = started_provider([
        initialize_response(),
        control(
            "req_2",
            json!({"authUrl": AUTHORIZE, "requiresUserAction": true, "callbackExpected": true}),
        ),
        control(
            "req_3",
            json!({"mcpServers": [{"name": "docs", "status": "connected"}]}),
        ),
    ])
    .await;

    let start = provider.start_mcp_sign_in("docs").await.unwrap();

    assert_eq!(start.authorization_url.as_deref(), Some(AUTHORIZE));
    let writes = handle.writes.lock().unwrap().clone();
    let request = writes
        .iter()
        .find(|write| write["request"]["subtype"] == "mcp_authenticate")
        .expect("mcp_authenticate control request");
    assert_eq!(request["request"]["serverName"], "docs");
    let event = loop {
        let event = provider.next_event().await.unwrap().unwrap();
        if event.kind == EventKind::McpOauthCompleted {
            break event;
        }
    };
    let completed = McpSignInCompleted::from_payload(&event.payload).unwrap();
    assert_eq!((completed.name.as_str(), completed.success), ("docs", true));
    let writes = handle.writes.lock().unwrap().clone();
    assert!(writes
        .iter()
        .any(|write| write["request"]["subtype"] == "mcp_status"));
}

#[tokio::test]
async fn a_server_claude_signs_in_without_the_browser_needs_no_page() {
    let (mut provider, _handle) = started_provider([
        initialize_response(),
        control("req_2", json!({"requiresUserAction": false})),
    ])
    .await;

    let start = provider.start_mcp_sign_in("docs").await.unwrap();

    assert_eq!(start.authorization_url, None);
}

fn control_error(request: &str) -> serde_json::Value {
    json!({"type":"control_response","response":{"subtype":"error","request_id":request,"error":"refused"}})
}

fn needs_auth() -> serde_json::Value {
    json!({"mcpServers": [{"name": "docs", "status": "needs-auth"}]})
}

fn subtypes(handle: &support::ScriptedTransportHandle) -> Vec<String> {
    handle
        .writes
        .lock()
        .unwrap()
        .iter()
        .filter_map(|write| write["request"]["subtype"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_pasted_address_finishes_the_sign_in_and_reconnects_the_server() {
    let (mut provider, handle) = started_provider([
        initialize_response(),
        control(
            "req_2",
            json!({"authUrl": AUTHORIZE, "requiresUserAction": true}),
        ),
        control("req_3", needs_auth()),
        control("req_4", json!({})),
        control("req_5", json!({})),
    ])
    .await;
    provider.start_mcp_sign_in("docs").await.unwrap();

    let finish = provider
        .complete_mcp_sign_in("docs", " localhost:4567/callback?code=c&state=s ")
        .await
        .unwrap();

    assert_eq!(finish, McpSignInFinish::SignedIn);
    let writes = handle.writes.lock().unwrap().clone();
    let submit = writes
        .iter()
        .find(|write| write["request"]["subtype"] == "mcp_oauth_callback_url")
        .expect("mcp_oauth_callback_url control request");
    assert_eq!(submit["request"]["serverName"], "docs");
    assert_eq!(
        submit["request"]["callbackUrl"],
        "http://localhost:4567/callback?code=c&state=s"
    );
    assert!(subtypes(&handle).contains(&"mcp_reconnect".to_owned()));
}

#[tokio::test]
async fn a_paste_without_a_started_sign_in_asks_to_start_again() {
    let (mut provider, handle) =
        started_provider([initialize_response(), control("req_2", needs_auth())]).await;

    let finish = provider
        .complete_mcp_sign_in("docs", "http://localhost:4567/callback?code=c")
        .await
        .unwrap();

    assert_eq!(
        finish,
        McpSignInFinish::Failed(McpSignInFailure::NotPending)
    );
    assert!(!subtypes(&handle).contains(&"mcp_oauth_callback_url".to_owned()));
}

#[tokio::test]
async fn a_server_already_connected_needs_no_paste() {
    let (mut provider, handle) = started_provider([
        initialize_response(),
        control(
            "req_2",
            json!({"mcpServers": [{"name": "docs", "status": "connected"}]}),
        ),
    ])
    .await;

    let finish = provider.complete_mcp_sign_in("docs", "x").await.unwrap();

    assert_eq!(finish, McpSignInFinish::SignedIn);
    assert!(!subtypes(&handle).contains(&"mcp_oauth_callback_url".to_owned()));
}

#[tokio::test]
async fn an_address_claude_refuses_keeps_the_sign_in_waiting() {
    let (mut provider, _handle) = started_provider([
        initialize_response(),
        control(
            "req_2",
            json!({"authUrl": AUTHORIZE, "requiresUserAction": true}),
        ),
        control("req_3", needs_auth()),
        control("req_4", needs_auth()),
        control_error("req_5"),
        control("req_6", needs_auth()),
        control("req_7", json!({})),
        control("req_8", json!({})),
    ])
    .await;
    provider.start_mcp_sign_in("docs").await.unwrap();

    let blank = provider.complete_mcp_sign_in("docs", "   ").await.unwrap();
    let refused = provider
        .complete_mcp_sign_in("docs", "http://localhost:4567/callback?code=c")
        .await
        .unwrap();
    let retried = provider
        .complete_mcp_sign_in("docs", "http://localhost:4567/callback?code=c")
        .await
        .unwrap();

    assert_eq!(
        blank,
        McpSignInFinish::Failed(McpSignInFailure::WrongAddress)
    );
    assert_eq!(
        refused,
        McpSignInFinish::Failed(McpSignInFailure::NotAccepted)
    );
    assert_eq!(retried, McpSignInFinish::SignedIn);
}
