use serde_json::{json, Value};

use super::super::super::agent_chat_test_support::store_with_workspace;
use super::super::super::*;

fn schema() -> Value {
    json!({"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"]})
}

async fn running_task(store: &RuntimeStore, task_id: &str, schema: Option<Value>) {
    let input = NewChatOrchestrationTask {
        task_id: task_id.into(),
        kind: ChatOrchestrationTaskKind::Delegate,
        caller_scope: "chat:parent".into(),
        parent_task_id: None,
        parent_chat_id: Some("parent".into()),
        child_chat_id: Some("child".into()),
        project_id: Some("project".into()),
        workspace_id: Some("ws".into()),
        host_id: Some("local".into()),
        target: ChatOrchestrationTarget::Chat {
            chat_id: "child".into(),
        },
        title: None,
        role: None,
        brief: "Check it.".into(),
        notify: ChatOrchestrationNotify::Always,
        launch_options: Some(match schema {
            Some(schema) => json!({ OUTPUT_SCHEMA_KEY: schema }),
            None => json!({}),
        }),
    };
    store
        .create_chat_orchestration_task(input, None)
        .await
        .unwrap();
    let mut running = ChatOrchestrationTaskTransition::new(
        [ChatOrchestrationTaskStatus::Preparing],
        ChatOrchestrationTaskStatus::Running,
    );
    running.child_turn_id = Some(format!("turn-{task_id}"));
    store
        .transition_chat_orchestration_task(task_id, &running)
        .await
        .unwrap();
}

async fn settle(store: &RuntimeStore, task_id: &str, to: ChatOrchestrationTaskStatus) {
    let transition =
        ChatOrchestrationTaskTransition::new([ChatOrchestrationTaskStatus::Running], to);
    store
        .transition_chat_orchestration_task(task_id, &transition)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_running_task_takes_an_output_and_a_later_one_replaces_it_without_a_revision_bump() {
    let (_dir, store) = store_with_workspace("ws").await;
    running_task(&store, "task", Some(schema())).await;
    let before = store
        .chat_orchestration_task("task")
        .await
        .unwrap()
        .unwrap();
    let target = store.chat_orchestration_output_task("child").await.unwrap();
    assert_eq!(target.unwrap().task_id, "task");
    store
        .submit_chat_orchestration_output("task", &json!({"ok": false}))
        .await
        .unwrap()
        .unwrap();
    let task = store
        .submit_chat_orchestration_output("task", &json!({"ok": true}))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.output, Some(json!({"ok": true})));
    assert!(task.output_submitted_at.is_some());
    assert_eq!(task.revision, before.revision);
}

#[tokio::test]
async fn a_completed_task_owes_its_output_once_and_a_cancelled_one_takes_none() {
    let (_dir, store) = store_with_workspace("ws").await;
    running_task(&store, "owed", Some(schema())).await;
    settle(&store, "owed", ChatOrchestrationTaskStatus::Completed).await;
    let owed = store
        .chat_orchestration_task("owed")
        .await
        .unwrap()
        .unwrap();
    assert!(owed.owes_output());
    assert!(store
        .submit_chat_orchestration_output("owed", &json!({"ok": true}))
        .await
        .unwrap()
        .is_some());
    assert!(store
        .submit_chat_orchestration_output("owed", &json!({"ok": false}))
        .await
        .unwrap()
        .is_none());
    assert!(store
        .chat_orchestration_output_task("child")
        .await
        .unwrap()
        .is_none());

    running_task(&store, "stopped", Some(schema())).await;
    settle(&store, "stopped", ChatOrchestrationTaskStatus::Cancelled).await;
    assert!(store
        .submit_chat_orchestration_output("stopped", &json!({"ok": true}))
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn an_open_task_answers_before_an_owed_one_and_a_task_without_a_schema_takes_none() {
    let (_dir, store) = store_with_workspace("ws").await;
    running_task(&store, "plain", None).await;
    assert!(store
        .chat_orchestration_output_task("child")
        .await
        .unwrap()
        .is_none());
    assert!(store
        .submit_chat_orchestration_output("plain", &json!({"ok": true}))
        .await
        .unwrap()
        .is_none());
    settle(&store, "plain", ChatOrchestrationTaskStatus::Completed).await;
    running_task(&store, "owed", Some(schema())).await;
    settle(&store, "owed", ChatOrchestrationTaskStatus::Completed).await;
    running_task(&store, "open", Some(schema())).await;
    let target = store.chat_orchestration_output_task("child").await.unwrap();
    assert_eq!(target.unwrap().task_id, "open");
}

#[tokio::test]
async fn an_output_survives_a_store_reopen() {
    let (dir, store) = store_with_workspace("ws").await;
    running_task(&store, "task", Some(schema())).await;
    store
        .submit_chat_orchestration_output("task", &json!({"ok": true}))
        .await
        .unwrap();
    drop(store);
    let reopened = RuntimeStore::open(dir.path()).await.unwrap();
    let task = reopened
        .chat_orchestration_task("task")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.output, Some(json!({"ok": true})));
    assert_eq!(task.output_schema(), Some(&schema()));
}

#[tokio::test]
async fn a_followup_does_not_copy_the_output_schema() {
    let (_dir, store) = store_with_workspace("ws").await;
    running_task(&store, "original", Some(schema())).await;
    settle(&store, "original", ChatOrchestrationTaskStatus::Completed).await;
    let ChatOrchestrationFollowupOutcome::Created(followup) = store
        .create_chat_orchestration_followup(&ChatOrchestrationFollowup {
            task_id: "followup".into(),
            followup_of: "original".into(),
            child_chat_id: "child".into(),
            child_turn_id: "turn-2".into(),
            origin: "a background continuation".into(),
        })
        .await
        .unwrap()
    else {
        panic!("follow-up was not created");
    };
    assert!(followup.output_schema().is_none());
    let target = store.chat_orchestration_output_task("child").await.unwrap();
    assert_eq!(target.unwrap().task_id, "original");
}
