use alera_core::runtime::ChatOrchestrationTaskStatus as Status;
use serde_json::{json, Value};

use super::super::delegation_tests::delegate_payload;
use super::super::test_support::{error_code, human, TestHarness, TEST_DEADLINE};
use super::{brief_text, check_output, parse_output_schema};
use crate::terminal_host::host_error::HostError;

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {"ok": {"type": "boolean"}},
        "required": ["ok"],
        "additionalProperties": false
    })
}

fn message(error: &HostError) -> String {
    error.wire_message()
}

#[test]
fn a_schema_must_be_a_small_compilable_object() {
    assert_eq!(parse_output_schema(&json!({})).unwrap(), None);
    assert_eq!(
        parse_output_schema(&json!({"outputSchema": null})).unwrap(),
        None
    );
    assert_eq!(
        parse_output_schema(&json!({"outputSchema": schema()})).unwrap(),
        Some(schema())
    );
    let not_object = parse_output_schema(&json!({"outputSchema": "x"})).unwrap_err();
    assert!(message(&not_object).contains("JSON Schema object"));
    let invalid = parse_output_schema(&json!({"outputSchema": {"type": 5}})).unwrap_err();
    assert!(message(&invalid).contains("not a usable JSON Schema"));
    let large = json!({"outputSchema": {"description": "x".repeat(32_000)}});
    assert!(message(&parse_output_schema(&large).unwrap_err()).contains("32000 characters"));
}

#[test]
fn a_submission_is_parsed_checked_and_explained() {
    assert_eq!(
        check_output(&schema(), r#"{"ok":true}"#),
        Ok(json!({"ok": true}))
    );
    assert_eq!(
        check_output(&schema(), "{ok"),
        Err("json is not valid JSON text.".to_owned())
    );
    let mismatch = check_output(&schema(), r#"{"ok":"yes","extra":1}"#).unwrap_err();
    assert!(mismatch.starts_with("The result does not match the schema."));
    assert!(mismatch.contains("at /ok"), "{mismatch}");
    let long = check_output(
        &json!({"type": "integer"}),
        &format!("\"{}\"", "é".repeat(3_000)),
    );
    assert_eq!(long.unwrap_err().chars().count(), 2_000);
}

#[test]
fn the_brief_ends_with_how_to_return_the_result() {
    assert_eq!(brief_text("Do it.", None), "Do it.");
    let text = brief_text("Do it.", Some(&schema()));
    assert!(text.starts_with("Do it.\n\n"));
    assert!(text.contains("chat_submit_output"));
    assert!(text.contains(&schema().to_string()));
}

async fn delegated_with_schema(harness: &TestHarness, request_id: &str) -> (Value, String) {
    let parent = harness.create_chat("ws-a", "auto").await;
    harness
        .send_human(&parent, "parent", "Delegate a typed task.")
        .await;
    let caller = harness.agent(&parent).await;
    let mut payload = delegate_payload(request_id, json!({"workspace":{"workspaceId":"ws-a"}}));
    payload["outputSchema"] = schema();
    let task = harness
        .service
        .handle("delegate", &payload, &caller)
        .await
        .unwrap();
    let child = task["childChatId"].as_str().unwrap().to_owned();
    (task, child)
}

#[tokio::test]
async fn a_child_submits_a_checked_output_that_task_reads_return_after_a_restart() {
    let harness = TestHarness::new().await;
    let (task, child) = delegated_with_schema(&harness, "typed").await;
    let task_id = task["taskId"].as_str().unwrap().to_owned();
    let agent = harness.agent(&child).await;
    let snapshot = harness.runtime.snapshot(&child).await.unwrap();
    let brief = snapshot["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type"] == "user_message")
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(brief.starts_with("Inspect only the child brief.\n\n"));
    assert!(brief.contains("chat_submit_output"));

    let rejected = harness
        .service
        .handle("submitOutput", &json!({"json": r#"{"ok":"yes"}"#}), &agent)
        .await
        .unwrap_err();
    assert_eq!(error_code(&rejected), "output_rejected");
    assert!(message(&rejected).contains("at /ok"));
    let accepted = harness
        .service
        .handle("submitOutput", &json!({"json": r#"{"ok":true}"#}), &agent)
        .await
        .unwrap();
    assert_eq!(accepted, json!({"taskId": task_id, "accepted": true}));
    let person = harness
        .service
        .handle(
            "submitOutput",
            &json!({"json": r#"{"ok":true}"#}),
            &human("desktop"),
        )
        .await
        .unwrap_err();
    assert_eq!(error_code(&person), "unsupported");

    let control = harness.control(&child).await;
    tokio::time::timeout(TEST_DEADLINE, control.wait_turns(1))
        .await
        .unwrap();
    control.complete(1, "Done.");
    harness.task_status(&task_id, Status::Completed).await;
    let harness = harness.restart().await;
    let read = harness
        .service
        .handle("task", &json!({"taskId": task_id}), &human("desktop"))
        .await
        .unwrap();
    assert_eq!(read["task"]["output"], json!({"ok": true}));
    assert_eq!(read["task"]["outputRequested"], true);
    assert!(read["task"]["outputSubmittedAt"].is_string());
    harness.finish().await;
}

#[tokio::test]
async fn wait_until_output_holds_a_completed_task_that_still_owes_it() {
    let harness = TestHarness::new().await;
    let (task, child) = delegated_with_schema(&harness, "owed").await;
    let task_id = task["taskId"].as_str().unwrap().to_owned();
    let control = harness.control(&child).await;
    tokio::time::timeout(TEST_DEADLINE, control.wait_turns(1))
        .await
        .unwrap();
    control.complete(1, "Done without a result.");
    harness.task_status(&task_id, Status::Completed).await;
    let caller = human("desktop");
    let held = harness
        .service
        .handle(
            "wait",
            &json!({"taskIds": [task_id], "waitSeconds": 1, "untilOutput": true}),
            &caller,
        )
        .await
        .unwrap();
    assert_eq!(held["timedOut"], true);
    let settled = harness
        .service
        .handle(
            "wait",
            &json!({"taskIds": [task_id], "waitSeconds": 1}),
            &caller,
        )
        .await
        .unwrap();
    assert_eq!(settled["timedOut"], false);
    assert!(settled["tasks"][0].get("output").is_none());
    harness.finish().await;
}

#[tokio::test]
async fn a_send_asks_for_a_result_only_with_a_reply() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    let error = harness
        .service
        .handle(
            "send",
            &json!({"requestId": "plain", "chatId": chat, "message": "Hi.", "outputSchema": schema()}),
            &human("desktop"),
        )
        .await
        .unwrap_err();
    assert!(message(&error).contains("outputSchema needs expectReply"));
    harness.finish().await;
}
