use std::sync::Arc;
use std::time::Duration;

use alera_provider_protocol::{EventKind, FailureClass, ProviderEvent, ProviderKind};
use serde_json::{json, Value};

use crate::terminal_host::server::chat_orchestration::mock_provider::MockProviderFactory;
use crate::terminal_host::server::checkout_buffer_guards_tests;

use super::super::commands::CallerCtx;
use super::super::events::NullSink;
use super::super::session::{ChatSession, SessionDeps};
use super::super::wire::ChatTurn;
use super::super::{AgentChatRuntime, ChatActivity, CreateChatInput, InstanceDirectory};

const TIMESTAMP: &str = "2026-10-25T10:00:00.000Z";

async fn session_fixture() -> (tempfile::TempDir, ChatSession) {
    let (root, actor) = checkout_buffer_guards_tests::fixture().await;
    let store = actor.runtime_store.clone();
    let factory = Arc::new(MockProviderFactory::default());
    let instances = Arc::new(InstanceDirectory::default());
    let runtime = AgentChatRuntime::new(
        store.clone(),
        factory.clone(),
        Arc::new(store.clone()),
        Box::new(NullSink),
        instances.clone(),
    );
    let created = runtime
        .create(
            CreateChatInput {
                workspace_id: "task".into(),
                provider_instance_id: Some("codex".into()),
                ..Default::default()
            },
            CallerCtx::runtime(),
            None,
        )
        .await
        .unwrap();
    runtime.shutdown().await;
    let deps = SessionDeps {
        store: store.clone(),
        factory,
        hooks: Default::default(),
        sink: Arc::new(NullSink),
        tabs: Arc::new(store),
        activity: Arc::new(ChatActivity::default()),
        instances,
        flush_delay: Duration::ZERO,
        stop_timing: Default::default(),
        titles: None,
    };
    let session = ChatSession::load(created["chatId"].as_str().unwrap(), deps)
        .await
        .unwrap();
    (root, session)
}

fn start_turn(session: &mut ChatSession, id: &str) {
    let turn: ChatTurn = serde_json::from_value(json!({
        "turnId": id, "status": "running", "startedAt": TIMESTAMP,
        "provider": "codex", "providerInstanceId": "codex", "generation": 1,
    }))
    .unwrap();
    session.header.upsert_turn(turn);
    session.header.session.active_turn_id = Some(id.into());
}

fn event(session: &ChatSession, kind: EventKind, payload: Value) -> ProviderEvent {
    ProviderEvent::new(
        ProviderKind::Codex,
        "codex",
        session.header.chat_id.clone(),
        kind,
        payload,
        None,
    )
}

#[tokio::test]
async fn a_failed_turn_keeps_the_provider_text_and_its_failure_class() {
    let (_root, mut session) = session_fixture().await;
    start_turn(&mut session, "turn-1");
    let failed = event(
        &session,
        EventKind::TurnCompleted,
        json!({
            "state": "failed",
            "errorMessage": "You've hit your usage limit.",
            "failureClass": "usage_limit",
        }),
    );
    session.apply_provider_event(failed).await;
    let turn = session.header.turn_mut("turn-1").unwrap().clone();
    assert_eq!(turn.status, "failed");
    assert_eq!(
        turn.error_message.as_deref(),
        Some("You've hit your usage limit.")
    );
    assert_eq!(turn.failure_class, Some(FailureClass::UsageLimit));
    assert_eq!(
        serde_json::to_value(&turn).unwrap()["failureClass"],
        "usage_limit"
    );
    assert_eq!(
        session.header.session.error_message.as_deref(),
        Some("You've hit your usage limit.")
    );
}

#[tokio::test]
async fn an_unclassified_or_completed_turn_records_no_failure_class() {
    let (_root, mut session) = session_fixture().await;
    start_turn(&mut session, "turn-1");
    let failed = event(
        &session,
        EventKind::TurnCompleted,
        json!({ "state": "failed", "errorMessage": "boom", "failureClass": "unknown" }),
    );
    session.apply_provider_event(failed).await;
    let turn = session.header.turn_mut("turn-1").unwrap().clone();
    assert_eq!(turn.failure_class, None);
    assert!(serde_json::to_value(&turn)
        .unwrap()
        .get("failureClass")
        .is_none());

    start_turn(&mut session, "turn-2");
    let completed = event(
        &session,
        EventKind::TurnCompleted,
        json!({ "state": "completed" }),
    );
    session.apply_provider_event(completed).await;
    assert_eq!(
        session.header.turn_mut("turn-2").unwrap().failure_class,
        None
    );
}

#[tokio::test]
async fn a_raw_413_failure_reads_as_too_large() {
    let (_root, mut session) = session_fixture().await;
    start_turn(&mut session, "turn-1");
    let failed = event(
        &session,
        EventKind::TurnCompleted,
        json!({ "state": "failed", "errorMessage": "API Error: 413 <html>nginx</html>" }),
    );
    session.apply_provider_event(failed).await;
    let turn = session.header.turn_mut("turn-1").unwrap().clone();
    assert_eq!(
        turn.error_message.as_deref(),
        Some(alera_provider_protocol::REQUEST_TOO_LARGE_MESSAGE)
    );
}

#[tokio::test]
async fn compact_needs_a_provider_with_compaction() {
    let (_root, mut session) = session_fixture().await;
    assert!(session.supports_compact_command("/compact"));
    session.header.provider = "cursor".into();
    assert!(!session.supports_compact_command(" /COMPACT "));
    assert!(session.supports_compact_command("/compact now please"));
    assert!(session.supports_compact_command("hello"));
    session.header.session.commands =
        alera_provider_protocol::ProviderSlashCommand::from_native("compact", None, None)
            .into_iter()
            .collect();
    assert!(session.supports_compact_command("/compact"));
}

#[tokio::test]
async fn compact_waits_for_the_pending_transcript_handoff() {
    let (_root, mut session) = session_fixture().await;
    session.handoff_pending = true;
    let input: super::super::commands::SendInput = serde_json::from_value(json!({
        "client_message_id": "c1", "text": "/compact", "attachments": [], "delivery": "auto",
    }))
    .unwrap();
    let error = session
        .start_turn(input, &CallerCtx::runtime())
        .await
        .unwrap_err();
    assert_eq!(error.wire_response(1)["errorCode"], "nothingToCompact");
    assert!(session.header.turns.is_empty());
    assert!(session.handoff_pending);
}

#[tokio::test]
async fn a_dropped_prompt_sends_its_handoff_again() {
    let (_root, mut session) = session_fixture().await;
    session.has_items = true;
    start_turn(&mut session, "turn-1");
    let interrupted = json!({"state": "interrupted", "promptDropped": true});
    session
        .apply_provider_event(event(
            &session,
            EventKind::TurnCompleted,
            interrupted.clone(),
        ))
        .await;
    // Without a handoff in the turn there is nothing to send again.
    assert!(!session.handoff_pending);

    start_turn(&mut session, "turn-2");
    let turn = session.header.turn_mut("turn-2").unwrap().clone();
    let marker = session.handoff_marker(&turn, TIMESTAMP);
    session.insert_item(marker);
    session
        .apply_provider_event(event(&session, EventKind::TurnCompleted, interrupted))
        .await;
    assert!(session.handoff_pending);
}

/// A live provider that does nothing; only its presence matters.
struct IdleProvider;

#[async_trait::async_trait]
impl alera_provider_protocol::Provider for IdleProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Codex
    }
    fn capabilities(&self) -> alera_provider_protocol::ProviderCapabilities {
        Default::default()
    }
    fn session(&self) -> Option<&alera_provider_protocol::ProviderSession> {
        None
    }
    async fn initialize(&mut self) -> Result<(), alera_provider_protocol::ProviderError> {
        Ok(())
    }
    async fn start_session(
        &mut self,
        _: alera_provider_protocol::SessionStartInput,
    ) -> Result<alera_provider_protocol::ProviderSession, alera_provider_protocol::ProviderError>
    {
        Err(alera_provider_protocol::ProviderError::Unsupported(
            "no launch".into(),
        ))
    }
    async fn send_turn(
        &mut self,
        _: alera_provider_protocol::TurnInput,
    ) -> Result<alera_provider_protocol::TurnStartResult, alera_provider_protocol::ProviderError>
    {
        Err(alera_provider_protocol::ProviderError::Unsupported(
            "no inference".into(),
        ))
    }
    async fn interrupt(
        &mut self,
        _: alera_provider_protocol::InterruptInput,
    ) -> Result<(), alera_provider_protocol::ProviderError> {
        Ok(())
    }
    async fn respond(
        &mut self,
        _: alera_provider_protocol::RuntimeResponse,
    ) -> Result<(), alera_provider_protocol::ProviderError> {
        Ok(())
    }
    async fn next_event(
        &mut self,
    ) -> Result<Option<ProviderEvent>, alera_provider_protocol::ProviderError> {
        Ok(None)
    }
    async fn close(&mut self) -> Result<(), alera_provider_protocol::ProviderError> {
        Ok(())
    }
}

fn exited(session: &ChatSession, exit_kind: &str) -> ProviderEvent {
    event(
        session,
        EventKind::SessionExited,
        json!({"reason": "Pi process exited", "exitKind": exit_kind}),
    )
}

#[tokio::test]
async fn an_orderly_exit_while_idle_stops_the_session_instead_of_failing_it() {
    let (_root, mut session) = session_fixture().await;
    session.provider = Some(Box::new(IdleProvider));
    let exit = exited(&session, "orderly");
    session.apply_provider_event(exit).await;
    assert!(session.provider.is_none());
    assert_eq!(session.header.session.status, "stopped");
    assert_eq!(session.header.session.error_message, None);
    let recovery = session.header.recovery.clone().unwrap_or(Value::Null);
    assert_ne!(recovery["kind"], "providerExited");
}

#[tokio::test]
async fn an_orderly_exit_during_a_turn_still_fails_it() {
    let (_root, mut session) = session_fixture().await;
    session.provider = Some(Box::new(IdleProvider));
    start_turn(&mut session, "turn-1");
    let exit = exited(&session, "orderly");
    session.apply_provider_event(exit).await;
    assert_eq!(session.header.session.status, "error");
    assert_eq!(session.header.turn_mut("turn-1").unwrap().status, "failed");
    assert_eq!(
        session.header.recovery.as_ref().unwrap()["kind"],
        "providerExited"
    );
}

#[tokio::test]
async fn an_exit_the_provider_calls_an_error_fails_even_while_idle() {
    let (_root, mut session) = session_fixture().await;
    session.provider = Some(Box::new(IdleProvider));
    let exit = exited(&session, "error");
    session.apply_provider_event(exit).await;
    assert_eq!(session.header.session.status, "error");
    assert_eq!(
        session.header.session.error_message.as_deref(),
        Some("The provider session exited.")
    );
}
