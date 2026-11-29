mod support;

use alera_provider_protocol::{mcp_sign_in_server, EventKind, McpSignInCompleted, Provider};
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
