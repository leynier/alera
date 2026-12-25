//! A remote host reports the state of its own terminals only.

use serde_json::{json, Value};

use super::super::checkout_buffer_guards_tests::fixture;
use super::super::ServerActor;
use crate::agent_status::AgentHookEvent;
use crate::terminal_host::session::Session;

/// `proxied` runs on the remote host `ssh`, `local` on the desktop. Neither has
/// a stored tab.
async fn desktop() -> (tempfile::TempDir, ServerActor) {
    let (root, mut actor) = fixture().await;
    let mut remote = actor
        .runtime_store
        .find_workspace("task")
        .await
        .unwrap()
        .unwrap();
    remote.host_id = "ssh".into();
    actor.runtime_store.upsert_workspace(remote).await.unwrap();
    for (session_id, workspace_id) in [("proxied", "task"), ("local", "sibling")] {
        let mut session = Session::driver_test_stub(session_id, 80, 24);
        session.workspace_id = workspace_id.into();
        session.tab_id = format!("{session_id}-tab");
        actor.sessions.insert(session_id.into(), session);
    }
    actor
        .runtime_store
        .set_agent_status_hook_settings(&alera_core::runtime::RuntimeAgentStatusHookSettings {
            claude: true,
            ..Default::default()
        })
        .await
        .unwrap();
    (root, actor)
}

fn state(actor: &ServerActor, handle: &str) -> Option<&'static str> {
    actor
        .agent_presence
        .get(handle)
        .map(|presence| presence.state.as_str())
}

fn entries(state: Value) -> Value {
    let entry = |handle: &str| {
        let mut entry = json!({"terminalSessionId": handle, "agentType": "claude"});
        entry
            .as_object_mut()
            .unwrap()
            .extend(state.as_object().unwrap().clone());
        entry
    };
    json!([entry("local"), entry("proxied")])
}

#[tokio::test]
async fn a_forwarded_status_changes_only_terminals_of_its_host() {
    let (_root, mut actor) = desktop().await;
    let done = entries(json!({"state": "done"}));
    actor
        .orchestration_agent_status(&json!({"originHostId": "ssh", "entries": done}))
        .await
        .unwrap();
    assert_eq!(state(&actor, "proxied"), Some("done"));
    assert_eq!(state(&actor, "local"), None);

    actor
        .orchestration_agent_status(&json!({"entries": entries(json!({"state": "working"}))}))
        .await
        .unwrap();
    assert_eq!(
        state(&actor, "local"),
        Some("working"),
        "the desktop itself"
    );

    let gone = entries(json!({"removed": true}));
    actor
        .orchestration_agent_status(&json!({"originHostId": "ssh", "entries": gone}))
        .await
        .unwrap();
    assert_eq!(state(&actor, "proxied"), None);
    assert_eq!(state(&actor, "local"), Some("working"));
}

#[tokio::test]
async fn a_relayed_hook_changes_only_terminals_of_its_host() {
    let (_root, mut actor) = desktop().await;
    let hook = |handle: &str, workspace_id: &str| AgentHookEvent {
        terminal_session_id: handle.into(),
        workspace_id: workspace_id.into(),
        tab_id: format!("{handle}-tab"),
        agent_type: "claude".into(),
        payload: json!({"hook_event_name": "UserPromptSubmit", "prompt": "fix it"}),
        event_name: Some("UserPromptSubmit".into()),
    };
    actor
        .handle_board_agent_hook(hook("local", "sibling"), Some("ssh"))
        .await;
    assert_eq!(state(&actor, "local"), None);
    actor
        .handle_board_agent_hook(hook("proxied", "task"), Some("other"))
        .await;
    assert_eq!(state(&actor, "proxied"), None, "another remote host");
    actor
        .handle_board_agent_hook(hook("proxied", "task"), Some("ssh"))
        .await;
    assert_eq!(state(&actor, "proxied"), Some("working"));
    actor
        .handle_board_agent_hook(hook("local", "sibling"), None)
        .await;
    assert_eq!(state(&actor, "local"), Some("working"), "its own hooks");
}

/// The scope check reads stored tabs, so a live session without one is looked
/// up when the request arrives.
#[tokio::test]
async fn a_live_terminal_without_a_tab_is_still_the_desktops() {
    let (_root, mut actor) = desktop().await;
    for (request_type, field) in [
        ("orchestration.check", "terminal"),
        ("orchestration.dispatch", "to"),
        ("orchestration.agentSpawnTimeout", "terminal"),
    ] {
        let payload = json!({"originHostId": "ssh", field: "local"});
        let error = actor
            .handle_orchestration_request(3, 1, request_type, &payload)
            .await
            .unwrap_err()
            .wire_message();
        assert!(error.contains("in its own workspaces"), "{error}");
        assert!(error.contains("on the desktop"), "{error}");
    }
    let own = json!({"originHostId": "ssh", "terminal": "proxied"});
    for (id, payload) in [
        (2, own),
        (3, json!({"terminal": "local"})),
        (
            4,
            json!({"originHostId": "ssh", "terminal": "local", "all": true}),
        ),
    ] {
        actor
            .handle_orchestration_request(3, id, "orchestration.check", &payload)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_message_names_the_remote_host_it_came_from() {
    let (_root, mut actor) = desktop().await;
    let mut message = json!({"from": "proxied", "to": "local", "subject": "hello"});
    let local = actor.orchestration_send(&message).await.unwrap();
    assert!(
        local["messages"][0].get("external_meta").is_none(),
        "{local}"
    );
    message["originHostId"] = json!("ssh");
    let remote = actor.orchestration_send(&message).await.unwrap();
    assert_eq!(
        remote["messages"][0]["external_meta"]["origin"],
        json!({"surface": "host", "hostId": "ssh", "hostName": "ssh"}),
        "{remote}"
    );
}
