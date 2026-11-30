//! `agentChat.mcpSignIn` and `agentChat.mcpSignIn.complete` through a real
//! runtime-host socket and the production Codex JSONL transport, against the
//! deterministic fixture peer.

#![cfg(unix)]

use serde_json::json;

#[allow(
    dead_code,
    reason = "The shared socket fixture also supports broader lifecycle tests."
)]
#[path = "support/agent_chat_socket_host.rs"]
mod agent_chat_socket_host;

use agent_chat_socket_host::{Host, WORKSPACE};

#[test]
fn a_sign_in_starts_codex_login_on_the_chat_thread_and_returns_its_page() {
    let host = Host::start();
    let mut desktop = host.connect();
    host.seed(&mut desktop);
    let status = desktop.ok("status.get", json!({}));
    assert!(status["runtimeCapabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("agentChatMcpSignInV1")));

    let created = desktop.create();
    let chat = created["chatId"].as_str().unwrap();
    let early = desktop.request(
        "agentChat.mcpSignIn",
        json!({"requestId": "sign-in-early", "chatId": chat, "server": "docs"}),
    );
    assert_eq!(early["ok"], false);
    assert_eq!(early["errorCode"], "providerUnavailable");
    host.assert_no_provider_start();

    desktop.ok(
        "agentChat.send",
        json!({"requestId": "send-1", "chatId": chat, "workspaceId": WORKSPACE,
               "clientMessageId": "message-1", "text": "hello"}),
    );
    desktop.wait_snapshot(chat, |snapshot| {
        snapshot["session"]["status"] == "ready"
            && snapshot["turns"]
                .as_array()
                .is_some_and(|all| all.len() == 1)
    });

    let request = json!({"requestId": "sign-in-1", "chatId": chat, "server": "docs"});
    let answer = desktop.ok("agentChat.mcpSignIn", request.clone());
    assert_eq!(answer["completesOnHost"], true);
    assert_eq!(answer["signedIn"], false);
    assert!(answer["authorizationUrl"]
        .as_str()
        .unwrap()
        .starts_with("https://auth.fixture.test/authorize"));
    let logins = host.inputs("mcpServer/oauth/login");
    assert_eq!(logins.len(), 1);
    let params = &logins[0]["message"]["params"];
    assert_eq!(params["name"], "docs");
    assert!(params["threadId"]
        .as_str()
        .unwrap()
        .starts_with("fixture-thread-"));
    assert_eq!(desktop.ok("agentChat.mcpSignIn", request), answer);
    assert_eq!(
        host.inputs("mcpServer/oauth/login").len(),
        1,
        "a replay started a second login"
    );
}

/// The `mcpSignIn` status of the chat's `docs` notice.
fn notice_status(snapshot: &serde_json::Value) -> Option<String> {
    snapshot["items"].as_array()?.iter().find_map(|item| {
        let sign_in = &item["data"]["mcpSignIn"];
        (sign_in["server"] == "docs").then(|| sign_in["status"].as_str().unwrap().to_owned())
    })
}

#[test]
fn a_pasted_address_is_checked_against_the_pending_codex_login() {
    let host = Host::start();
    let mut desktop = host.connect();
    host.seed(&mut desktop);
    let status = desktop.ok("status.get", json!({}));
    assert!(status["runtimeCapabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("agentChatMcpSignInCompleteV1")));
    let created = desktop.create();
    let chat = created["chatId"].as_str().unwrap();
    desktop.ok(
        "agentChat.send",
        json!({"requestId": "send-1", "chatId": chat, "workspaceId": WORKSPACE,
               "clientMessageId": "message-1", "text": "mcp"}),
    );
    desktop.wait_snapshot(chat, |snapshot| {
        notice_status(snapshot).as_deref() == Some("required")
    });
    let paste = |id: &str, callback: &str| json!({"requestId": id, "chatId": chat, "server": "docs", "callbackUrl": callback});

    let early = desktop.request(
        "agentChat.mcpSignIn.complete",
        paste(
            "paste-early",
            "http://127.0.0.1:4567/callback?code=c&state=fixture",
        ),
    );
    assert_eq!(early["errorCode"], "mcpSignInExpired");

    desktop.ok(
        "agentChat.mcpSignIn",
        json!({"requestId": "sign-in-1", "chatId": chat, "server": "docs"}),
    );
    desktop.wait_snapshot(chat, |snapshot| {
        notice_status(snapshot).as_deref() == Some("pending")
    });
    let wrong = desktop.request(
        "agentChat.mcpSignIn.complete",
        paste(
            "paste-1",
            "http://127.0.0.1:4567/callback?code=c&state=other",
        ),
    );
    assert_eq!(wrong["ok"], false);
    assert_eq!(wrong["errorCode"], "mcpSignInWrongAddress");
    let snapshot = desktop.ok("agentChat.snapshot", json!({"chatId": chat}));
    assert_eq!(notice_status(&snapshot).as_deref(), Some("pending"));
}
