use super::{
    ActivityOutcome, NewOrchestrationTask, OrchestrationDispatchStatus, OrchestrationGateStatus,
    OrchestrationTaskStatus, RuntimeStore, STALL_GATE_OPTIONS, STALL_GATE_RESUMED,
};

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open(dir.path()).await.unwrap();
    (dir, store)
}

/// A dispatched task whose lease has expired, i.e. a stalled worker.
async fn stalled_task(store: &RuntimeStore) -> String {
    let task = store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "implement it".to_string(),
            task_title: None,
            display_name: None,
            deps: Vec::new(),
            parent_id: None,
            created_by_terminal_handle: Some("coord".to_string()),
            run_id: None,
            workspace_id: "ws".to_string(),
            coordinator_handle: "coord".to_string(),
            result_schema: None,
        })
        .await
        .unwrap();
    store
        .create_orchestration_dispatch(&task.id, "worker-1")
        .await
        .unwrap();
    // A threshold in the future expires everything currently dispatched.
    let stalled = store
        .stall_expired_orchestration_dispatches("2999-01-01 00:00:00")
        .await
        .unwrap();
    assert_eq!(stalled.len(), 1);
    task.id
}

#[tokio::test]
async fn a_stall_gate_leaves_the_dispatch_and_the_task_alone() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    assert_eq!(gate.status, OrchestrationGateStatus::Pending);
    assert_eq!(gate.options, STALL_GATE_OPTIONS);

    // The worker may still be running, so nothing about it may be reported as
    // finished: the task stays stalled and the dispatch keeps its status.
    let task = store
        .orchestration_task_by_id(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, OrchestrationTaskStatus::Stalled);
    let dispatch = store
        .active_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.status, OrchestrationDispatchStatus::Stalled);
}

#[tokio::test]
async fn an_ordinary_gate_still_refuses_a_stalled_task() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let error = store
        .create_orchestration_gate(&task_id, "choose", &[])
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains("cannot be gated"),
        "unexpected error: {error}"
    );
}

#[tokio::test]
async fn opening_a_stall_gate_twice_reuses_the_pending_one() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    let first = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    let second = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    assert_eq!(first.id, second.id);
}

#[tokio::test]
async fn a_stall_gate_needs_a_stalled_task() {
    let (_dir, store) = store().await;
    let task = store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "implement it".to_string(),
            task_title: None,
            display_name: None,
            deps: Vec::new(),
            parent_id: None,
            created_by_terminal_handle: Some("coord".to_string()),
            run_id: None,
            workspace_id: "ws".to_string(),
            coordinator_handle: "coord".to_string(),
            result_schema: None,
        })
        .await
        .unwrap();

    assert!(store
        .create_orchestration_stall_gate(&task.id, "still alive?")
        .await
        .is_err());
}

#[tokio::test]
async fn resolved_stall_gates_are_reported_until_the_task_leaves_stalled() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());

    store
        .resolve_gate(&gate.id, "keepWaiting", None)
        .await
        .unwrap();
    let pending = store.resolved_stall_gates().await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].resolution.as_deref(), Some("keepWaiting"));

    store
        .resume_stalled_orchestration_dispatch(&task_id)
        .await
        .unwrap();
    // Once the task is out of stalled the decision has been acted on.
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());
}

#[tokio::test]
async fn a_decision_is_not_applied_to_a_later_stall() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let answered = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    store
        .resolve_gate(&answered.id, "killAndFailover", None)
        .await
        .unwrap();
    assert_eq!(store.resolved_stall_gates().await.unwrap().len(), 1);
    store
        .resume_stalled_orchestration_dispatch(&task_id)
        .await
        .unwrap();
    store
        .stall_expired_orchestration_dispatches("2999-01-01 00:00:00")
        .await
        .unwrap();

    // The question about the second stall is open: the first answer is not
    // an answer to it.
    let asked = store
        .create_orchestration_stall_gate(&task_id, "and now?")
        .await
        .unwrap();
    assert_ne!(asked.id, answered.id);
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());

    store
        .resolve_gate(&asked.id, "keepWaiting", None)
        .await
        .unwrap();
    let decisions = store.resolved_stall_gates().await.unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0].id, asked.id);
}

#[tokio::test]
async fn a_stall_nobody_was_asked_about_finds_no_decision() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let answered = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    store
        .resolve_gate(&answered.id, "keepWaiting", None)
        .await
        .unwrap();
    sqlx::query("UPDATE orchestrationTasks SET stalled_at = '2999-01-01 00:00:00' WHERE id = ?")
        .bind(&task_id)
        .execute(store.pool())
        .await
        .unwrap();

    assert!(store.resolved_stall_gates().await.unwrap().is_empty());
}

#[tokio::test]
async fn resuming_restarts_the_lease_instead_of_re_stalling() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    store
        .resume_stalled_orchestration_dispatch(&task_id)
        .await
        .unwrap();

    let task = store
        .orchestration_task_by_id(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, OrchestrationTaskStatus::Dispatched);
    assert_eq!(task.stalled_at, None);
    let dispatch = store
        .active_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(dispatch.status, OrchestrationDispatchStatus::Dispatched);
    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_stalled_dispatch_is_reported_only_while_it_is_stalled() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;

    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_some());

    store
        .recover_stalled_orchestration_task(
            &task_id,
            OrchestrationTaskStatus::Ready,
            Some("coord"),
            "worker inspected and stopped",
            true,
        )
        .await
        .unwrap();
    assert!(store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn activity_from_a_stalled_worker_revives_it_and_resolves_its_gate_as_resumed() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();
    let dispatch = store
        .stalled_orchestration_dispatch_for_task(&task_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(
        store
            .record_orchestration_activity(&dispatch.id)
            .await
            .unwrap(),
        ActivityOutcome::Revived
    );
    let resolved = store
        .resolve_stall_gate_as_resumed(&task_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(resolved.id, gate.id);
    assert_eq!(resolved.status, OrchestrationGateStatus::Resolved);
    assert_eq!(resolved.resolution.as_deref(), Some(STALL_GATE_RESUMED));
    // Nobody may act on a worker that recovered on its own.
    assert!(store.resolved_stall_gates().await.unwrap().is_empty());
    assert!(store
        .resolve_stall_gate_as_resumed(&task_id)
        .await
        .unwrap()
        .is_none());
    let task = store
        .orchestration_task_by_id(&task_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.status, OrchestrationTaskStatus::Dispatched);
}

#[tokio::test]
async fn a_stall_gate_only_takes_its_fixed_options() {
    let (_dir, store) = store().await;
    let task_id = stalled_task(&store).await;
    let gate = store
        .create_orchestration_stall_gate(&task_id, "still alive?")
        .await
        .unwrap();

    let error = store
        .resolve_gate(&gate.id, "Keep Waiting", None)
        .await
        .unwrap_err()
        .to_string();
    assert!(error.starts_with("gate_invalid_resolution: "), "{error}");
    assert!(store
        .resolve_gate(&gate.id, STALL_GATE_RESUMED, None)
        .await
        .is_err());
    store
        .resolve_gate(&gate.id, "abortStage", None)
        .await
        .unwrap();
}
