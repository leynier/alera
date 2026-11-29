mod support;

use alera_provider_opencode::{HttpResponse, OpenCodeGeneration};
use alera_provider_protocol::{EventKind, Provider, TurnInput};
use serde_json::{json, Value};
use support::started;

fn event(event_type: &str, data: Value) -> Value {
    let mut data = data;
    data["sessionID"] = json!("ses_native");
    json!({ "type": event_type, "data": data })
}

fn goal(status: &str) -> Value {
    event(
        "rpc.opencode.goal.changed",
        json!({ "goal": { "objective": "all tests pass", "status": status, "rounds": 1 } }),
    )
}

#[tokio::test]
async fn goal_changes_show_on_the_session_and_goal_executions_open_turns() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::V2).await;
    transport.push(&goal("active"));
    transport.push(&event("session.execution.started", json!({})));
    transport.push(&event("session.execution.succeeded", json!({})));
    // OpenCode keeps working toward the goal on its own.
    transport.push(&event("session.execution.started", json!({})));
    transport.push(&goal("complete"));
    transport.push(&event("session.execution.succeeded", json!({})));
    transport.push(&event("session.execution.started", json!({})));

    let updated = provider.next_event().await.unwrap().unwrap();
    assert_eq!(updated.kind, EventKind::SessionGoalUpdated);
    assert_eq!(updated.payload["goal"]["status"], "active");
    assert_eq!(updated.payload["goal"]["objective"], "all tests pass");
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStateChanged
    );
    let first = provider.next_event().await.unwrap().unwrap();
    assert_eq!(first.kind, EventKind::TurnCompleted);

    let adopted = provider.next_event().await.unwrap().unwrap();
    assert_eq!(adopted.kind, EventKind::TurnStarted);
    assert_eq!(
        adopted.payload["agentStarted"]["origin"],
        "goalContinuation"
    );
    assert_ne!(adopted.turn_id, first.turn_id);
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStateChanged
    );
    let completed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(completed.payload["goal"]["status"], "complete");
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.turn_id, adopted.turn_id);
    // A finished goal starts no turn.
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStateChanged
    );
    assert!(provider.session().unwrap().active_turn_id.is_none());
}

#[tokio::test]
async fn clearing_a_goal_that_is_not_set_completes_the_turn() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::V2).await;
    transport.hold_open();
    transport.push(&event("session.execution.succeeded", json!({})));
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::TurnCompleted
    );
    transport.http.push_response(HttpResponse::new(
        200,
        serde_json::to_vec(&json!({"data":[{"name":"goal"}]})).unwrap(),
    ));
    transport.http.push_response(HttpResponse::new(
        400,
        serde_json::to_vec(&json!({"name":"CommandExecutionError","message":"No goal is set."}))
            .unwrap(),
    ));
    provider
        .send_turn(TurnInput::text("app-thread", "/goal clear"))
        .await
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::TurnStarted
    );
    let ended = provider.next_event().await.unwrap().unwrap();
    assert_eq!(ended.kind, EventKind::TurnCompleted);
    assert_eq!(ended.payload["state"], "completed");
}
