//! Task ids an agent got wrong, archiving a chat that still delegates,
//! cancelling a task with messages its parent queued, the sender line of an
//! agent's message, and the answers a thread read shows.

use alera_core::runtime::ChatOrchestrationTaskStatus as Status;
use serde_json::json;

use super::delegation_tests::delegate_payload;
use super::test_support::{error_code, human, TestHarness, TEST_DEADLINE};

/// An agent parent with a running turn, and a task it delegated to a new
/// child whose first turn runs.
async fn agent_delegation(
    harness: &TestHarness,
) -> (String, super::OrchestrationCaller, String, String) {
    let parent = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&parent, "parent", "Delegate.").await;
    let agent = harness.agent(&parent).await;
    let mut payload = delegate_payload("hygiene", json!({"workspace": {"workspaceId": "ws-a"}}));
    payload["notify"] = json!("always");
    payload["title"] = json!("Review the parser");
    let response = harness
        .service
        .handle("delegate", &payload, &agent)
        .await
        .unwrap();
    let child = response["childChatId"].as_str().unwrap().to_owned();
    harness.control(&child).await.wait_turns(1).await;
    (
        parent,
        agent,
        response["taskId"].as_str().unwrap().to_owned(),
        child,
    )
}

#[tokio::test]
async fn an_unknown_task_id_names_the_agents_open_tasks() {
    let harness = TestHarness::new().await;
    let (_, agent, task, _) = agent_delegation(&harness).await;
    for (verb, payload) in [
        ("task", json!({"taskId": "missing"})),
        (
            "cancel",
            json!({"taskId": "missing", "requestId": "cancel-missing"}),
        ),
        ("wait", json!({"taskIds": ["missing"], "waitSeconds": 0})),
    ] {
        let error = harness
            .service
            .handle(verb, &payload, &agent)
            .await
            .unwrap_err();
        assert_eq!(error_code(&error), "task_not_found", "{verb}");
        let message = error.wire_message();
        assert!(
            message.contains(&format!("{task} (Review the parser)")),
            "{verb}: {message}"
        );
    }
    let error = harness
        .service
        .handle("task", &json!({"taskId": "missing"}), &human("desktop"))
        .await
        .unwrap_err();
    assert_eq!(error.wire_message(), "Task not found.");
    harness.finish().await;
}

#[tokio::test]
async fn a_chat_that_still_delegates_is_not_archived() {
    let harness = TestHarness::new().await;
    let (parent, _, task, child) = agent_delegation(&harness).await;
    let error = harness
        .service
        .require_no_running_delegated_tasks(&parent)
        .await
        .unwrap_err();
    assert_eq!(error_code(&error), "delegatedTasksRunning");
    assert!(
        error.wire_message().contains(&task),
        "{}",
        error.wire_message()
    );
    harness.control(&child).await.complete(1, "Done.");
    harness.task_status(&task, Status::Completed).await;
    harness
        .service
        .require_no_running_delegated_tasks(&parent)
        .await
        .unwrap();
    harness.finish().await;
}

#[tokio::test]
async fn an_agents_message_names_its_sender_and_cancel_drops_its_queued_ones() {
    let harness = TestHarness::new().await;
    let (parent, agent, task, child) = agent_delegation(&harness).await;
    let control = harness.control(&child).await;
    let brief = control.turns.lock().unwrap()[0].input.clone();
    assert!(
        brief.starts_with(&format!(
            "[Alera: the agent in Alera chat \"{parent}\" sent this message, not the user.]\n\n"
        )),
        "{brief}"
    );
    harness
        .service
        .handle(
            "send",
            &json!({"requestId": "queued", "chatId": child, "message": "Then check the docs.",
                "delivery": "queue"}),
            &agent,
        )
        .await
        .unwrap();
    let queued =
        |snapshot: &serde_json::Value| snapshot["queue"].as_array().map_or(0, |queue| queue.len());
    assert_eq!(queued(&harness.runtime.snapshot(&child).await.unwrap()), 1);
    harness
        .service
        .handle(
            "cancel",
            &json!({"requestId": "cancel", "taskId": task}),
            &agent,
        )
        .await
        .unwrap();
    tokio::time::timeout(TEST_DEADLINE, async {
        while queued(&harness.runtime.snapshot(&child).await.unwrap()) != 0 {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the parent's queued message was not dropped");
    harness.finish().await;
}

#[tokio::test]
async fn a_thread_read_shows_the_answer_to_a_question() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&chat, "ask", "Ask me.").await;
    let control = harness.control(&chat).await;
    control.wait_turns(1).await;
    control.request_input(1, "q1");
    let request = tokio::time::timeout(TEST_DEADLINE, async {
        loop {
            let snapshot = harness.runtime.snapshot(&chat).await.unwrap();
            if let Some(id) = snapshot["pendingRequests"][0]["requestId"].as_str() {
                return id.to_owned();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    harness
        .service
        .handle(
            "respond",
            &json!({"requestId": "answer", "chatId": chat, "runtimeRequestId": request,
                "response": {"type": "userInput", "answers": {"choice": "staging"}}}),
            &human("desktop"),
        )
        .await
        .unwrap();
    let read = harness
        .service
        .handle("read", &json!({"chatId": chat}), &human("desktop"))
        .await
        .unwrap();
    let answer = read["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["origin"]["kind"] == "questionAnswer")
        .unwrap_or_else(|| panic!("no answer in {read}"));
    assert_eq!(answer["role"], "user");
    assert!(
        answer["text"].as_str().unwrap().contains("staging"),
        "{answer}"
    );
    harness.finish().await;
}

#[tokio::test]
async fn a_provider_exit_notes_the_background_work_it_cut_off() {
    use alera_provider_protocol::EventKind;
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&chat, "start", "Start a helper.").await;
    let control = harness.control(&chat).await;
    control.wait_turns(1).await;
    control.event(
        EventKind::TaskStarted,
        1,
        json!({"taskId": "helper", "awaited": true}),
    );
    control.complete(1, "Started a helper.");
    control.event(EventKind::SessionExited, 1, json!({"reason": "crashed"}));
    let notes = tokio::time::timeout(TEST_DEADLINE, async {
        loop {
            let snapshot = harness.runtime.snapshot(&chat).await.unwrap();
            if let Some(notes) = snapshot["pendingTurnNotes"].as_array() {
                return notes.clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the exit left no note");
    let note = notes[0].as_str().unwrap();
    assert!(
        note.starts_with("Note: the agent's process exited"),
        "{note}"
    );
    assert!(note.contains("- subagent: sub-agent (id helper)"), "{note}");
    harness.finish().await;
}
