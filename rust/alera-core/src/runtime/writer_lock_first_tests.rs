//! Every method that begins with [`RuntimeStore::begin_write`] has a row here.
//! While another connection writes, it must wait even for its first read: a
//! method that reads first answers at once, with what it read or as locked.

use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::task::Poll;
use std::time::Duration;

use anyhow::Result;
use chrono::Utc;
use serde_json::json;
use uuid::Uuid;

use super::super::checkout_store_tests::{fixture, workspace};
use super::super::*;
use super::RUNTIME_DATABASE_FILE_NAME;

type Row<'a> = (&'static str, Pin<Box<dyn Future<Output = Result<()>> + 'a>>);

/// Calls each method on a connection of its own, so none waits for the pool.
macro_rules! rows {
    ($path:expr, $($method:ident($($argument:expr),* $(,)?);)+) => {
        vec![$({
            let store = RuntimeStore::connect($path).await.unwrap();
            let row: Row<'_> = (
                stringify!($method),
                Box::pin(async move { store.$method($($argument),*).await.map(drop) }),
            );
            row
        }),+]
    };
}

/// Runs the rows together and returns those that answered within `limit`.
async fn answers(rows: &mut Vec<Row<'_>>, limit: Duration) -> Vec<(&'static str, Result<()>)> {
    let mut answered = Vec::new();
    let all = poll_fn(|context| {
        rows.retain_mut(|(method, row)| match row.as_mut().poll(context) {
            Poll::Ready(answer) => {
                answered.push((*method, answer));
                false
            }
            Poll::Pending => true,
        });
        if rows.is_empty() {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    });
    let _ = tokio::time::timeout(limit, all).await;
    answered
}

#[tokio::test]
async fn methods_that_read_before_they_write_wait_for_another_writer() {
    let (directory, store, _) = fixture().await;
    let source = &store
        .insert_workspace(workspace("task", "local", "/repo", WorkspaceKind::Main))
        .await
        .unwrap();
    let other = &workspace("other", "local", "/repo", WorkspaceKind::Main);
    let mut destination = source.clone();
    destination.kind = WorkspaceKind::Linked;
    destination.path = "/worktrees/task".into();
    let prepared = &WorkspaceRelocation {
        id: "prepared".into(),
        source: source.clone(),
        destination,
        repository_path: "/repo".into(),
        original_branch: "main".into(),
        source_commit: "1111111111111111111111111111111111111111".into(),
        replacement_branch: None,
        replacement_commit: None,
        destination_original_branch: None,
        destination_original_commit: None,
        move_changes: true,
        recovery_stash_oid: None,
        phase: WorkspaceRelocationPhase::Prepared,
    };
    let completed = WorkspaceRelocation {
        id: "completed".into(),
        phase: WorkspaceRelocationPhase::Completed,
        ..prepared.clone()
    };
    sqlx::query("INSERT INTO workspaceRelocations(id, workspaceId, projectId, hostId, dataJson, completed) VALUES ('completed', 'task', 'project', 'local', ?, 1)")
        .bind(serde_json::to_string(&completed).unwrap())
        .execute(store.pool())
        .await
        .unwrap();
    let setup = &RelocationSetupReceipt {
        relocation_id: "completed".into(),
        config: ProjectConfig::default(),
        attempt_id: None,
        report: None,
    };
    let now = Utc::now();
    let actor = json!({"kind": "localCli"});
    let definition: &AutomationDefinition = &serde_json::from_value(json!({
        "id": "missing", "slug": "missing", "name": "Missing", "promptTemplate": "Review",
        "schedule": {"recurring": {"cron": "0 * * * *", "timezone": "UTC"}},
        "target": {"freshTab": {"workspaceId": "task", "agentProfileId": "profile"}},
        "state": "draft", "revision": 0, "createdBy": actor, "modifiedBy": actor,
        "createdAt": now, "updatedAt": now,
    }))
    .unwrap();
    let run: &AutomationRun = &serde_json::from_value(json!({
        "id": "missing", "automationId": "missing", "number": 1, "occurrenceKey": "once",
        "scheduledAt": now, "trigger": "scheduled", "status": "success", "attemptCount": 1,
        "createdAt": now, "updatedAt": now,
    }))
    .unwrap();
    let precheck = &OwnerAutomationPrecheckRequest {
        operation_id: Uuid::new_v4().to_string(),
        workspace: None,
        origin_id: "origin".into(),
        run_id: "run".into(),
        project_id: "missing".into(),
        path: "/missing".into(),
        precheck: AutomationPrecheck {
            command: "true".into(),
            timeout_seconds: 10,
        },
    };
    let closing = &TerminalLifecycleOperation {
        id: "closing".into(),
        workspace: source.clone(),
        tab_id: "tab".into(),
        session_id: "session".into(),
        session_generation: 1,
        initiator_epoch: None,
        action: TerminalLifecycleAction::Close,
        closure_verified: false,
    };
    let device = &MobileDevice {
        id: "device".into(),
        display_name: "Device".into(),
        token_hash: "token".into(),
        public_key_b64: None,
        permission: MobileDevicePermission::FullControl,
        paired_at: now,
        last_seen_at: None,
        revoked_at: None,
    };
    let task = || NewOrchestrationTask {
        spec: "task".into(),
        task_title: None,
        display_name: None,
        deps: vec!["missing".into()],
        parent_id: None,
        created_by_terminal_handle: None,
        run_id: None,
        workspace_id: "task".into(),
        coordinator_handle: "coordinator".into(),
        result_schema: None,
    };
    let path = &directory.path().join(RUNTIME_DATABASE_FILE_NAME);

    let mut rows = rows![path,
        release_automation_bound_tab("missing", "test");
        clear_automation_bound_target("missing", "test");
        release_automation_bound_tabs_for_tab("missing", "test");
        clear_automation_bound_targets_for_workspace("missing", "test");
        request_automation_shared_cleanup(run, source, now);
        begin_automation_precheck_process(run, definition, "operation", "linux", None);
        register_owner_automation_precheck(precheck);
        claim_owner_automation_precheck(precheck, "linux", None);
        finish_owner_automation_precheck(precheck, &OwnerAutomationPrecheckOutcome::Passed);
        create_orchestration_task_with_contract(task(), None);
        accept_orchestration_dispatch("missing", "terminal", "hash");
        fail_orchestration_startup("missing", "test");
        fail_orchestration_dispatch_with_result("missing", "test", None);
        complete_orchestration_dispatch("missing", "terminal", "{}");
        create_scoped_orchestration_dispatch("missing", "terminal", None, "task", "coordinator", None, "keep");
        create_orchestration_gate("missing", "Continue?", &[]);
        create_planned_orchestration_coordinator_run("run", None, 1000, "task", 1, NewRunPlan::default());
        create_orchestration_stall_gate("missing", "Continue?");
        cancel_orchestration_task("missing", "test");
        update_orchestration_task_status("missing", OrchestrationTaskStatus::Ready, None);
        create_run_gate("missing", RunGateKind::Plan, "Continue?");
        claim_relocation_setup(setup);
        begin_workspace_relocation(prepared);
        commit_remote_workspace_relocation("missing");
        record_remote_workspace_relocation_preparation("missing", prepared);
        record_remote_workspace_relocation_receipt("missing", prepared);
        claim_mobile_pairing_offer("missing", "hash", device.clone());
        remove_project("missing");
        retire_verified_automation_shared_workspace(run, source);
        begin_terminal_lifecycle_operation(closing);
        transfer_workspace_contents(other, source);
        begin_workspace_process_job(source, "operation", "linux", None);
        record_workspace_terminal_launch("task");
    ];
    let count = rows.len();

    let mut writer = store.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query("UPDATE projects SET name = 'Renamed' WHERE id = 'project'")
        .execute(&mut *writer)
        .await
        .unwrap();
    let early = answers(&mut rows, Duration::from_secs(1)).await;
    assert!(
        early.is_empty(),
        "{} of {count} answered while another connection was writing: {early:#?}",
        early.len()
    );
    writer.commit().await.unwrap();

    let answered = answers(&mut rows, Duration::from_secs(20)).await;
    assert_eq!(answered.len(), count);
    for (method, answer) in answered {
        let message = answer.err().map(|error| format!("{error:#}"));
        assert!(
            !message.as_deref().unwrap_or_default().contains("locked"),
            "{method}: {message:?}"
        );
    }
}
