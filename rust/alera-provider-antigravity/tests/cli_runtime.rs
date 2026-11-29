//! The `agy acp` 1.5 CLI: Alera identifies as itself, refuses 1.4, runs
//! sessions in `default` or agy's `auto`, answers what the runtime mode
//! grants, and steers a running turn with the next prompt.

use alera_agent_transport::MockTransport;
use alera_provider_antigravity::{AntigravityProvider, AntigravityProviderConfig};
use alera_provider_protocol::{
    EventKind, Provider, ProviderError, RuntimeMode, SessionStartInput, TurnInput,
};
use serde_json::{json, Value};

fn initialize(version: &str) -> Value {
    json!({"jsonrpc":"2.0","id":1,"result":{
        "protocolVersion":1,
        "agentCapabilities":{"loadSession":true,"promptCapabilities":{"image":true,"embeddedContext":true}},
        "agentInfo":{"name":"Antigravity ACP Server","version":version},
        "authMethods":[{"id":"oauth-personal","name":"Log in with Google"}]
    }})
}

fn session_new(id: u64) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":{
        "sessionId":"agy-session",
        "modes":{"currentModeId":"default","availableModes":[
            {"id":"default"},{"id":"accept-edits"},{"id":"auto"},{"id":"plan"}
        ]},
        "configOptions":[{"id":"mode","name":"Mode","category":"mode","type":"select",
            "currentValue":"default","options":[
                {"value":"default"},{"value":"accept-edits"},{"value":"auto"},{"value":"plan"}
            ]}]
    }})
}

async fn started(
    frames: Vec<Value>,
    mode: RuntimeMode,
    cwd: Option<std::path::PathBuf>,
) -> AntigravityProvider<MockTransport> {
    let mut provider = AntigravityProvider::with_transport(
        MockTransport::new(frames),
        AntigravityProviderConfig::default(),
    )
    .unwrap();
    let mut input = SessionStartInput::new("app-thread");
    input.runtime_mode = mode;
    input.cwd = cwd;
    provider.start_session(input).await.unwrap();
    provider
}

fn writes(provider: &AntigravityProvider<MockTransport>) -> Vec<Value> {
    provider.inner().client().transport().writes().to_vec()
}

#[tokio::test]
async fn initialize_identifies_as_alera_without_client_file_access() {
    let transport = MockTransport::new([
        initialize("1.5.20"),
        json!({"jsonrpc":"2.0","id":2,"result":{}}),
    ]);
    let mut provider =
        AntigravityProvider::with_transport(transport, AntigravityProviderConfig::default())
            .unwrap();
    provider.initialize().await.unwrap();
    let initialize = &writes(&provider)[0];
    assert_eq!(initialize["params"]["clientInfo"]["name"], "alera");
    assert_eq!(
        initialize["params"]["clientCapabilities"]["fs"],
        json!({"readTextFile":false,"writeTextFile":false})
    );
    assert!(provider.capabilities().steer);
}

#[tokio::test]
async fn a_1_4_runtime_is_refused_with_what_to_install() {
    let transport = MockTransport::new([initialize("agy_acp_server_1.4.3")]);
    let mut provider =
        AntigravityProvider::with_transport(transport, AntigravityProviderConfig::default())
            .unwrap();
    let Err(ProviderError::Unsupported(message)) =
        provider.start_session(SessionStartInput::new("t")).await
    else {
        panic!("a 1.4 runtime cannot start a session");
    };
    assert!(message.contains("1.4.3"), "{message}");
    assert!(message.contains("Antigravity CLI 1.5"), "{message}");
    assert!(writes(&provider)
        .iter()
        .all(|write| write["method"] != "session/new"));
}

#[tokio::test]
async fn full_access_stays_in_default_and_auto_uses_agys_auto() {
    let ok = |id: u64| json!({"jsonrpc":"2.0","id":id,"result":{}});
    let provider = started(
        vec![initialize("1.5.20"), ok(2), session_new(3)],
        RuntimeMode::FullAccess,
        None,
    )
    .await;
    assert!(writes(&provider)
        .iter()
        .all(|write| write["method"] != "session/set_config_option"));

    let provider = started(
        vec![initialize("1.5.20"), ok(2), session_new(3), ok(4)],
        RuntimeMode::Auto,
        None,
    )
    .await;
    let set = &writes(&provider)[3];
    assert_eq!(set["method"], "session/set_config_option");
    assert_eq!(set["params"]["configId"], "mode");
    assert_eq!(set["params"]["value"], "auto");
}

fn permission(id: &str, tool_call: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{
        "sessionId":"agy-session","toolCall":tool_call,
        "options":[{"optionId":"allow","kind":"allow_once","name":"Allow"},
                   {"optionId":"deny","kind":"reject_once","name":"Deny"}]
    }})
}

async fn next_kinds(
    provider: &mut AntigravityProvider<MockTransport>,
    count: usize,
) -> Vec<EventKind> {
    let mut kinds = Vec::new();
    for _ in 0..count {
        kinds.push(provider.next_event().await.unwrap().unwrap().kind);
    }
    kinds
}

#[tokio::test]
async fn auto_accept_edits_answers_edits_in_the_folder_and_asks_for_the_rest() {
    let folder = tempfile::tempdir().unwrap();
    let ok = |id: u64| json!({"jsonrpc":"2.0","id":id,"result":{}});
    let mut provider = started(
        vec![
            initialize("1.5.20"),
            ok(2),
            session_new(3),
            permission(
                "edit",
                json!({"toolCallId":"t1","kind":"edit","locations":[{"path":"a.rs"}]}),
            ),
            permission("run", json!({"toolCallId":"t2","kind":"execute"})),
        ],
        RuntimeMode::AutoAcceptEdits,
        Some(folder.path().to_owned()),
    )
    .await;
    provider
        .send_turn(TurnInput::text("app-thread", "edit it"))
        .await
        .unwrap();
    let kinds = next_kinds(&mut provider, 4).await;
    assert_eq!(kinds[0], EventKind::ThreadStarted);
    assert_eq!(kinds[1], EventKind::TurnStarted);
    assert_eq!(
        kinds[2],
        EventKind::Unknown("acp.permission.policy_allowed".into())
    );
    assert_eq!(kinds[3], EventKind::RequestOpened);
    let answered: Vec<_> = writes(&provider)
        .into_iter()
        .filter(|write| write.get("method").is_none())
        .collect();
    assert_eq!(answered.len(), 1);
    assert_eq!(answered[0]["id"], "edit");
    assert_eq!(answered[0]["result"]["outcome"]["optionId"], "allow");
    assert_eq!(provider.inner().pending_request_count(), 1);
}

#[tokio::test]
async fn a_steer_is_the_next_prompt_and_the_turn_ends_with_its_response() {
    let ok = |id: u64| json!({"jsonrpc":"2.0","id":id,"result":{}});
    let mut provider = started(
        vec![
            initialize("1.5.20"),
            ok(2),
            session_new(3),
            // The first prompt yields to the steer, which then ends the turn.
            json!({"jsonrpc":"2.0","id":4,"result":{"stopReason":"cancelled"}}),
            json!({"jsonrpc":"2.0","id":5,"result":{"stopReason":"end_turn"}}),
        ],
        RuntimeMode::ApprovalRequired,
        None,
    )
    .await;
    let turn = provider
        .send_turn(TurnInput::text("app-thread", "start"))
        .await
        .unwrap();
    assert!(provider
        .steer_turn(TurnInput::text("app-thread", "steer"), "turn:other")
        .await
        .is_err());
    provider
        .steer_turn(TurnInput::text("app-thread", "steer"), &turn.turn_id)
        .await
        .unwrap();
    let prompts: Vec<_> = writes(&provider)
        .into_iter()
        .filter(|write| write["method"] == "session/prompt")
        .collect();
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["params"]["prompt"][0]["text"], "steer");
    assert!(writes(&provider)
        .iter()
        .all(|write| write["method"] != "session/cancel"));
    let kinds = next_kinds(&mut provider, 4).await;
    assert_eq!(kinds[2], EventKind::Unknown("acp.response".into()));
    assert_eq!(kinds[3], EventKind::TurnCompleted);
}

#[tokio::test]
async fn update_steps_fill_the_task_list_and_call_mcp_tool_shows_the_tool() {
    let ok = |id: u64| json!({"jsonrpc":"2.0","id":id,"result":{}});
    let update = |update: Value| {
        json!({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":"agy-session","update":update}})
    };
    let mut provider = started(
        vec![
            initialize("1.5.20"),
            ok(2),
            session_new(3),
            update(json!({"sessionUpdate":"tool_call","toolCallId":"s1","title":"Run update_steps",
                "status":"in_progress","rawInput":{"steps":[{"title":"Read","status":"done"}]}})),
            update(json!({"sessionUpdate":"tool_call_update","toolCallId":"s1","status":"completed"})),
            update(json!({"sessionUpdate":"tool_call","toolCallId":"m1","kind":"execute",
                "title":"MCP Tool navigate_page","status":"in_progress",
                "rawInput":{"ServerName":"chrome","ToolName":"navigate_page","Arguments":{"url":"u"}}})),
        ],
        RuntimeMode::ApprovalRequired,
        None,
    )
    .await;
    provider
        .send_turn(TurnInput::text("app-thread", "go"))
        .await
        .unwrap();
    let _ = next_kinds(&mut provider, 2).await;
    let plan = provider.next_event().await.unwrap().unwrap();
    assert_eq!(plan.kind, EventKind::TurnPlanUpdated);
    let dropped = provider.next_event().await.unwrap().unwrap();
    assert!(matches!(
        dropped.kind,
        EventKind::TurnPlanUpdated | EventKind::Unknown(_)
    ));
    let mcp = provider.next_event().await.unwrap().unwrap();
    assert_eq!(mcp.kind, EventKind::ItemStarted);
    assert_eq!(mcp.payload["itemType"], "mcp_tool_call");
    assert_eq!(mcp.payload["data"]["toolName"], "navigate_page");
}

#[tokio::test]
async fn a_background_command_holds_the_chat_and_agys_wake_reply_is_a_turn() {
    let ok = |id: u64| json!({"jsonrpc":"2.0","id":id,"result":{}});
    let update = |update: Value| {
        json!({"jsonrpc":"2.0","method":"session/update","params":{
            "sessionId":"agy-session","update":update}})
    };
    let mut provider = started(
        vec![
            initialize("1.5.20"),
            ok(2),
            session_new(3),
            update(json!({"sessionUpdate":"tool_call","toolCallId":"build","kind":"execute",
                "title":"Run cargo build","status":"in_progress",
                "rawInput":{"CommandLine":"cargo build"}})),
            update(json!({"sessionUpdate":"tool_call","toolCallId":"server","kind":"execute",
                "title":"Run server","status":"in_progress",
                "rawInput":{"CommandLine":"npm run dev","IsDaemon":true}})),
            json!({"jsonrpc":"2.0","id":4,"result":{"stopReason":"end_turn"}}),
            update(json!({"sessionUpdate":"tool_call_update","toolCallId":"build","status":"completed"})),
            update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Built."}})),
            update(json!({"sessionUpdate":"usage_update","used":10,"size":100})),
        ],
        RuntimeMode::ApprovalRequired,
        None,
    )
    .await;
    provider
        .send_turn(TurnInput::text("app-thread", "build in the background"))
        .await
        .unwrap();
    let mut events = Vec::new();
    for _ in 0..11 {
        events.push(provider.next_event().await.unwrap().unwrap());
    }
    let kinds: Vec<_> = events.iter().map(|event| event.kind.clone()).collect();
    assert_eq!(
        kinds[2..],
        [
            EventKind::ItemStarted,
            EventKind::ItemStarted,
            EventKind::TurnCompleted,
            EventKind::TaskStarted,
            EventKind::ItemCompleted,
            EventKind::TaskCompleted,
            EventKind::TurnStarted,
            EventKind::ContentDelta,
            kinds[10].clone(),
        ]
    );
    assert_eq!(events[5].payload["taskId"], "build");
    assert_eq!(events[5].payload["awaited"], true);
    assert_eq!(events[7].payload["status"], "completed");
    let wake = &events[8];
    assert_eq!(
        wake.payload["agentStarted"]["origin"],
        "backgroundContinuation"
    );
    assert_eq!(events[9].turn_id, wake.turn_id);
    let end = provider.next_event().await.unwrap().unwrap();
    assert_eq!(end.kind, EventKind::TurnCompleted);
    assert_eq!(end.turn_id, wake.turn_id);
    assert!(provider.session().unwrap().active_turn_id.is_none());
}
