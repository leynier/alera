//! The paste-back end of the Codex MCP sign-in: a pasted callback address is
//! checked against the login's `redirect_uri` and `state`, delivered to
//! Codex's loopback page, and settled by `mcpServer/oauthLogin/completed`.

use alera_provider_codex::{CodexProvider, CodexProviderConfig, MockTransport};
use alera_provider_protocol::{
    EventKind, McpSignInFailure, McpSignInFinish, Provider, SessionStartInput,
};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn authorize(redirect: &str) -> String {
    let mut url = url::Url::parse("https://auth.example/authorize").unwrap();
    url.query_pairs_mut()
        .append_pair("redirect_uri", redirect)
        .append_pair("state", "s1");
    url.into()
}

fn completed(success: bool) -> Value {
    json!({
        "method": "mcpServer/oauthLogin/completed",
        "params": { "name": "docs", "success": success, "threadId": "native" },
    })
}

/// A Codex session whose `docs` login started with [redirect]; [after]
/// follows the login's answer.
async fn signing_in(redirect: &str, after: Vec<Value>) -> CodexProvider<MockTransport> {
    let frames = [
        json!({ "id": 1, "result": { "codexHome": "/tmp/codex", "userAgent": "test" } }),
        json!({ "id": 2, "result": { "thread": { "id": "native" } } }),
        json!({ "id": 3, "result": { "data": [] } }),
        json!({ "id": 4, "result": { "authorizationUrl": authorize(redirect) } }),
    ]
    .into_iter()
    .chain(after);
    let mut provider =
        CodexProvider::new(MockTransport::new(frames), CodexProviderConfig::default());
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    provider.start_mcp_sign_in("docs").await.unwrap();
    provider
}

/// Codex's callback page: answers one request and returns its request line.
async fn callback_page() -> (String, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let page = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = vec![0_u8; 4096];
        let read = stream.read(&mut request).await.unwrap();
        stream
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
            .await
            .unwrap();
        String::from_utf8_lossy(&request[..read])
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned()
    });
    (format!("http://127.0.0.1:{port}/callback"), page)
}

#[tokio::test]
async fn a_pasted_address_reaches_the_callback_page_and_signs_in() {
    let (redirect, page) = callback_page().await;
    let mut provider = signing_in(&redirect, vec![completed(true)]).await;
    let pasted = format!("{}?code=c&state=s1", redirect.trim_start_matches("http://"));

    let finish = provider
        .complete_mcp_sign_in("docs", &pasted)
        .await
        .unwrap();

    assert_eq!(finish, McpSignInFinish::SignedIn);
    assert_eq!(
        page.await.unwrap(),
        "GET /callback?code=c&state=s1 HTTP/1.1"
    );
    let commands = provider.next_event().await.unwrap().unwrap();
    assert_eq!(commands.kind, EventKind::SessionCommandsUpdated);
    let event = provider.next_event().await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::McpOauthCompleted);
}

#[tokio::test]
async fn a_server_that_refuses_the_sign_in_reports_it_rejected() {
    let (redirect, page) = callback_page().await;
    let mut provider = signing_in(&redirect, vec![completed(false)]).await;

    let finish = provider
        .complete_mcp_sign_in("docs", &format!("{redirect}?error=access_denied&state=s1"))
        .await
        .unwrap();

    assert_eq!(finish, McpSignInFinish::Failed(McpSignInFailure::Rejected));
    page.await.unwrap();
}

#[tokio::test]
async fn an_address_from_another_sign_in_is_refused_and_keeps_it_waiting() {
    let mut provider = signing_in("http://127.0.0.1:9/callback", vec![]).await;

    let other = provider
        .complete_mcp_sign_in("docs", "http://127.0.0.1:9/callback?code=c&state=s2")
        .await
        .unwrap();
    let elsewhere = provider
        .complete_mcp_sign_in("docs", "http://127.0.0.1:10/callback?code=c&state=s1")
        .await
        .unwrap();

    let wrong = McpSignInFinish::Failed(McpSignInFailure::WrongAddress);
    assert_eq!((other, elsewhere), (wrong, wrong));
}

#[tokio::test]
async fn a_callback_page_off_this_machine_is_unreachable() {
    let mut provider = signing_in("https://callback.example/oauth", vec![]).await;

    let finish = provider
        .complete_mcp_sign_in("docs", "https://callback.example/oauth?code=c&state=s1")
        .await
        .unwrap();

    assert_eq!(
        finish,
        McpSignInFinish::Failed(McpSignInFailure::UnreachableCallback)
    );
}

#[tokio::test]
async fn a_login_a_browser_here_already_finished_needs_no_delivery() {
    let mut provider = signing_in("http://127.0.0.1:9/callback", vec![completed(true)]).await;
    loop {
        let event = provider.next_event().await.unwrap().unwrap();
        if event.kind == EventKind::McpOauthCompleted {
            break;
        }
    }

    let finish = provider
        .complete_mcp_sign_in("docs", "anything")
        .await
        .unwrap();

    assert_eq!(finish, McpSignInFinish::SignedIn);
    let again = provider
        .complete_mcp_sign_in("docs", "anything")
        .await
        .unwrap();
    assert_eq!(again, McpSignInFinish::Failed(McpSignInFailure::NotPending));
}

#[tokio::test]
async fn a_paste_without_a_started_login_asks_to_start_again() {
    let mut provider = signing_in("http://127.0.0.1:9/callback", vec![]).await;

    let finish = provider
        .complete_mcp_sign_in("search", "http://127.0.0.1:9/callback?code=c&state=s1")
        .await
        .unwrap();

    assert_eq!(
        finish,
        McpSignInFinish::Failed(McpSignInFailure::NotPending)
    );
}

#[tokio::test]
async fn a_codex_that_never_reports_the_outcome_times_out() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let redirect = format!("http://127.0.0.1:{port}/callback");
    let mut provider = signing_in(&redirect, vec![]).await;

    let finish = provider
        .complete_mcp_sign_in("docs", &format!("{redirect}?code=c&state=s1"))
        .await
        .unwrap();

    assert_eq!(finish, McpSignInFinish::Failed(McpSignInFailure::TimedOut));
}
