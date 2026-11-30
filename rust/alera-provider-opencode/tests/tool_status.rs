mod support;

use alera_provider_opencode::OpenCodeGeneration;
use alera_provider_protocol::{EventKind, Provider};
use serde_json::{json, Value};
use support::started;

fn tool(event_type: &str, data: Value) -> Value {
    let mut data = data;
    data["sessionID"] = json!("ses_native");
    data["assistantMessageID"] = json!("msg_assistant");
    json!({ "type": event_type, "data": data })
}

fn bash_part(state: Value) -> Value {
    json!({
        "type": "message.part.updated",
        "properties": { "part": {
            "id": "prt_bash", "messageID": "msg_assistant", "sessionID": "ses_native",
            "type": "tool", "tool": "bash", "callID": "call_bash", "state": state
        } }
    })
}

#[tokio::test]
async fn a_v2_shell_command_that_exits_non_zero_fails() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::V2).await;
    transport.push(&tool(
        "session.tool.input.started",
        json!({ "id": "call-exit", "name": "shell" }),
    ));
    transport.push(&tool(
        "session.tool.success",
        json!({ "id": "call-exit", "metadata": { "status": "completed", "exit": 1 } }),
    ));
    transport.push(&tool(
        "session.tool.input.started",
        json!({ "id": "call-ok", "name": "shell" }),
    ));
    transport.push(&tool(
        "session.tool.success",
        json!({ "id": "call-ok", "metadata": { "exit": 0 } }),
    ));
    provider.next_event().await.unwrap();
    let failed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(failed.kind, EventKind::ItemCompleted);
    assert_eq!(failed.payload["status"], "failed");
    assert_eq!(failed.payload["title"], "shell");
    provider.next_event().await.unwrap();
    let passed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(passed.payload["status"], "completed");
}

#[tokio::test]
async fn a_v1_bash_part_that_exits_non_zero_fails() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::Legacy1).await;
    transport.push(&bash_part(
        json!({ "status": "completed", "metadata": { "exit": 2 } }),
    ));
    transport.push(&bash_part(
        json!({ "status": "completed", "metadata": { "exit": 0 } }),
    ));
    let failed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(failed.payload["status"], "failed");
    let passed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(passed.payload["status"], "completed");
}

#[tokio::test]
async fn a_successful_v2_todowrite_becomes_the_checklist() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::V2).await;
    transport.push(&tool(
        "session.tool.input.started",
        json!({ "id": "call-todo", "name": "todowrite" }),
    ));
    transport.push(&tool(
        "session.tool.called",
        json!({ "id": "call-todo", "input": { "todos": [] } }),
    ));
    transport.push(&tool(
        "session.tool.success",
        json!({ "id": "call-todo", "metadata": { "todos": [
            { "content": "Write the fix", "status": "completed" },
            { "content": "Drop it", "status": "cancelled" },
            { "content": "Add a test", "status": "in_progress" }
        ] } }),
    ));
    for _ in 0..2 {
        let hidden = provider.next_event().await.unwrap().unwrap();
        assert!(matches!(hidden.kind, EventKind::Unknown(_)));
    }
    let plan = provider.next_event().await.unwrap().unwrap();
    assert_eq!(plan.kind, EventKind::TurnPlanUpdated);
    assert_eq!(
        plan.payload["plan"],
        json!([
            { "content": "Write the fix", "status": "completed" },
            { "content": "Add a test", "status": "in_progress" }
        ])
    );
}

#[tokio::test]
async fn a_failed_or_unreadable_v2_todowrite_stays_a_tool_row() {
    let (mut provider, transport, _) = started(OpenCodeGeneration::V2).await;
    transport.push(&tool(
        "session.tool.input.started",
        json!({ "id": "call-todo", "name": "todowrite" }),
    ));
    transport.push(&tool(
        "session.tool.success",
        json!({ "id": "call-todo", "metadata": { "todos": [{ "content": "x", "status": "odd" }] } }),
    ));
    transport.push(&tool(
        "session.tool.input.started",
        json!({ "id": "call-todo-2", "name": "todowrite" }),
    ));
    transport.push(&tool(
        "session.tool.failed",
        json!({ "id": "call-todo-2", "error": { "message": "bad todos" } }),
    ));
    provider.next_event().await.unwrap();
    let unreadable = provider.next_event().await.unwrap().unwrap();
    assert_eq!(unreadable.kind, EventKind::ItemCompleted);
    assert_eq!(unreadable.payload["status"], "completed");
    provider.next_event().await.unwrap();
    let failed = provider.next_event().await.unwrap().unwrap();
    assert_eq!(failed.payload["status"], "failed");
    assert_eq!(failed.payload["detail"], "bad todos");
}
