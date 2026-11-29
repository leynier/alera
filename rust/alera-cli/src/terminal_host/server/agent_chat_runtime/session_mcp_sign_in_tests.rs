//! `agentChat.mcpSignIn`: a notice that names an MCP server needing a
//! sign-in carries it, the live provider starts the sign-in, and the
//! provider's `mcp.oauth.completed` settles the notice, or a pasted callback
//! address (`agentChat.mcpSignIn.complete`) finishes it.

use std::time::Duration;

use alera_provider_protocol::{EventKind, McpSignInFailure};
use serde_json::{json, Value};

use super::super::commands::{CallerCtx, ChatOp, PastedCallback};
use super::super::AgentChatRuntime;
use super::fixture::*;
use crate::terminal_host::host_error::HostResult;
use crate::terminal_host::server::chat_orchestration::test_support::TestHarness;
use std::sync::Arc;

const AUTHORIZE: &str =
    "https://auth.example/authorize?redirect_uri=http%3A%2F%2F127.0.0.1%3A4567%2Fcallback";

async fn sign_in(runtime: &AgentChatRuntime, chat: &str, server: &str) -> HostResult<Value> {
    runtime
        .command(
            chat,
            ChatOp::McpSignIn {
                server: server.into(),
            },
            CallerCtx::runtime(),
            None,
        )
        .await
}

const CALLBACK: &str = "http://127.0.0.1:4567/callback?code=c&state=s";

async fn paste(runtime: &AgentChatRuntime, chat: &str, callback: &str) -> HostResult<Value> {
    runtime
        .command(
            chat,
            ChatOp::McpSignInComplete {
                server: "docs".into(),
                callback_url: PastedCallback(callback.into()),
            },
            CallerCtx::runtime(),
            None,
        )
        .await
}

/// A chat whose `docs` notice is pending a started sign-in.
async fn pending_sign_in() -> (TestHarness, AgentChatRuntime, Arc<RecordingFactory>, String) {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Use the docs").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeWarning, 1, needs_sign_in("docs"));
    notice_once(&runtime, &chat, "required").await;
    *factory.recorded.mcp_sign_in_url.lock().unwrap() = Some(AUTHORIZE.into());
    sign_in(&runtime, &chat, "docs").await.unwrap();
    notice_once(&runtime, &chat, "pending").await;
    (harness, runtime, factory, chat)
}

/// The `mcpSignIn` of the chat's notice once it reads [status].
async fn notice_once(runtime: &AgentChatRuntime, chat: &str, status: &str) -> Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = runtime.snapshot(chat).await.unwrap();
            let found = snapshot["items"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|item| {
                    let sign_in = &item["data"]["mcpSignIn"];
                    (item["type"] == "notice" && sign_in["status"] == status)
                        .then(|| sign_in.clone())
                });
            if let Some(found) = found {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no notice reached {status}"))
}

fn needs_sign_in(server: &str) -> Value {
    json!({
        "message": format!("MCP server {server} failed to start."),
        "mcpSignIn": {"server": server},
    })
}

#[tokio::test]
async fn a_sign_in_starts_on_the_live_provider_and_its_completion_settles_the_notice() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Use the docs").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeWarning, 1, needs_sign_in("docs"));
    assert_eq!(
        notice_once(&runtime, &chat, "required").await,
        json!({"server": "docs", "status": "required"})
    );
    *factory.recorded.mcp_sign_in_url.lock().unwrap() = Some(AUTHORIZE.into());

    let answer = sign_in(&runtime, &chat, "docs").await.unwrap();

    assert_eq!(
        answer,
        json!({"authorizationUrl": AUTHORIZE, "completesOnHost": true, "signedIn": false})
    );
    assert_eq!(*factory.recorded.mcp_sign_ins.lock().unwrap(), ["docs"]);
    notice_once(&runtime, &chat, "pending").await;
    control.event(
        EventKind::McpOauthCompleted,
        1,
        json!({"name": "docs", "success": true}),
    );
    notice_once(&runtime, &chat, "signedIn").await;
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_failed_sign_in_shows_why_and_a_server_signed_in_elsewhere_needs_no_page() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Use the docs").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeWarning, 1, needs_sign_in("docs"));
    notice_once(&runtime, &chat, "required").await;
    control.event(
        EventKind::McpOauthCompleted,
        1,
        json!({"name": "docs", "success": false, "error": "access denied"}),
    );
    assert_eq!(
        notice_once(&runtime, &chat, "failed").await["error"],
        "access denied"
    );

    let answer = sign_in(&runtime, &chat, "docs").await.unwrap();

    assert_eq!(answer, json!({"authorizationUrl": null, "signedIn": true}));
    assert!(notice_once(&runtime, &chat, "signedIn").await["error"].is_null());
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_chat_whose_agent_is_not_running_refuses_the_sign_in() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;

    let error = sign_in(&runtime, &chat, "docs")
        .await
        .expect_err("no provider runs before the first message");

    assert_eq!(error.wire_response(0)["errorCode"], "providerUnavailable");
    assert!(sign_in(&runtime, &chat, " ").await.is_err());
    assert!(factory.recorded.mcp_sign_ins.lock().unwrap().is_empty());
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_notice_keeps_the_level_its_agent_gave_it() {
    let (_harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Hello").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(
        EventKind::RuntimeWarning,
        1,
        json!({"message": "Model fallback", "level": "info"}),
    );
    let level = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let snapshot = runtime.snapshot(&chat).await.unwrap();
            let level = snapshot["items"]
                .as_array()
                .unwrap()
                .iter()
                .find_map(|item| {
                    (item["type"] == "notice" && item["title"] == "Model fallback")
                        .then(|| item["data"]["level"].clone())
                });
            if let Some(level) = level {
                return level;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the notice is projected");
    assert_eq!(level, "info");
}

#[tokio::test]
async fn a_pasted_address_reaches_the_provider_and_signs_the_notice_in() {
    let (harness, runtime, factory, chat) = pending_sign_in().await;

    let answer = paste(&runtime, &chat, &format!("  {CALLBACK} "))
        .await
        .unwrap();

    assert_eq!(answer, json!({"signedIn": true}));
    assert_eq!(
        *factory.recorded.mcp_sign_in_callbacks.lock().unwrap(),
        [("docs".to_owned(), CALLBACK.to_owned())]
    );
    notice_once(&runtime, &chat, "signedIn").await;
    let snapshot = runtime.snapshot(&chat).await.unwrap().to_string();
    assert!(
        !snapshot.contains("code=c"),
        "the snapshot keeps no callback"
    );
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_paste_without_a_pending_sign_in_asks_to_start_again() {
    let (harness, runtime, factory) = fixture().await;
    let chat = create(&runtime, None).await;
    send(&runtime, &chat, "first", "Use the docs").await;
    let control = provider_control(&factory, &chat).await;
    control.wait_turns(1).await;
    control.event(EventKind::RuntimeWarning, 1, needs_sign_in("docs"));
    notice_once(&runtime, &chat, "required").await;

    let error = paste(&runtime, &chat, CALLBACK).await.unwrap_err();

    assert_eq!(error.wire_response(0)["errorCode"], "mcpSignInExpired");
    assert!(paste(&runtime, &chat, "  ").await.is_err());
    assert!(factory
        .recorded
        .mcp_sign_in_callbacks
        .lock()
        .unwrap()
        .is_empty());
    runtime.shutdown().await;
    harness.finish().await;
}

#[tokio::test]
async fn a_wrong_address_keeps_the_sign_in_and_a_refusal_fails_the_notice() {
    let (harness, runtime, factory, chat) = pending_sign_in().await;
    *factory.recorded.mcp_sign_in_failure.lock().unwrap() = Some(McpSignInFailure::WrongAddress);

    let wrong = paste(&runtime, &chat, "http://elsewhere.example/")
        .await
        .unwrap_err();

    assert_eq!(wrong.wire_response(0)["errorCode"], "mcpSignInWrongAddress");
    notice_once(&runtime, &chat, "pending").await;
    *factory.recorded.mcp_sign_in_failure.lock().unwrap() = Some(McpSignInFailure::Rejected);
    let refused = paste(&runtime, &chat, CALLBACK).await.unwrap_err();
    assert_eq!(refused.wire_response(0)["errorCode"], "mcpSignInFailed");
    let failed = notice_once(&runtime, &chat, "failed").await;
    assert_eq!(
        failed["error"],
        "docs didn't accept the sign-in. Start it again."
    );
    let expired = paste(&runtime, &chat, CALLBACK).await.unwrap_err();
    assert_eq!(expired.wire_response(0)["errorCode"], "mcpSignInExpired");
    runtime.shutdown().await;
    harness.finish().await;
}

#[test]
fn a_pasted_address_is_never_printed() {
    let op = ChatOp::McpSignInComplete {
        server: "docs".into(),
        callback_url: PastedCallback(CALLBACK.into()),
    };
    assert!(!format!("{op:?}").contains("code=c"));
}
