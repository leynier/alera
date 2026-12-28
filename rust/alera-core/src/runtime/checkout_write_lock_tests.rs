use std::future::Future;
use std::time::Duration;

use anyhow::Result;

use super::super::checkout_store_tests::{fixture, workspace};
use super::super::*;

/// Runs `mutation` while another connection holds the writer lock, commits
/// that writer's own `change`, and returns what the mutation answered.
///
/// SQLite refuses at once to turn a read into a write while the lock is taken,
/// so a mutation that reads first fails here without waiting.
async fn mutate_behind_another_writer<T: std::fmt::Debug + Send + 'static>(
    writer: &RuntimeStore,
    change: &'static str,
    mutation: impl Future<Output = Result<T>> + Send + 'static,
) -> Result<T> {
    let mut held = writer.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query(change).execute(&mut *held).await.unwrap();
    let mut mutation = tokio::spawn(mutation);
    let early = tokio::time::timeout(Duration::from_millis(500), &mut mutation).await;
    assert!(
        early.is_err(),
        "answered while another connection was writing: {early:?}"
    );
    held.commit().await.unwrap();
    mutation.await.unwrap()
}

const RENAME_PROJECT: &str = "UPDATE projects SET name = 'Renamed' WHERE id = 'project'";

#[tokio::test]
async fn registering_a_checkout_waits_for_another_writer() {
    let (directory, store, _) = fixture().await;
    let writer = RuntimeStore::open(directory.path()).await.unwrap();
    let owned = store.clone();

    let checkout = mutate_behind_another_writer(&writer, RENAME_PROJECT, async move {
        owned
            .register_project_checkout("project", "ssh", "/remote/project")
            .await
    })
    .await
    .unwrap();

    assert_eq!(checkout.path, "/remote/project");
    assert_eq!(
        store
            .find_project_checkout("project", "ssh")
            .await
            .unwrap()
            .unwrap()
            .id,
        checkout.id
    );
}

#[tokio::test]
async fn removing_a_checkout_sees_the_workspace_another_writer_just_added() {
    let (directory, store, _) = fixture().await;
    let writer = RuntimeStore::open(directory.path()).await.unwrap();
    store
        .register_project_checkout("project", "ssh", "/remote/project")
        .await
        .unwrap();
    store
        .insert_workspace(workspace("task", "local", "/repo", WorkspaceKind::Main))
        .await
        .unwrap();
    let owned = store.clone();

    let error = mutate_behind_another_writer(
        &writer,
        "UPDATE workspaces SET hostId = 'ssh' WHERE id = 'task'",
        async move { owned.remove_project_checkout("project", "ssh").await },
    )
    .await
    .unwrap_err();

    assert!(error.to_string().contains("1 workspace(s)"), "{error}");
    assert!(store
        .find_project_checkout("project", "ssh")
        .await
        .unwrap()
        .is_some());
}

#[tokio::test]
async fn a_remote_relocation_intent_waits_for_another_writer() {
    let (directory, store, _) = fixture().await;
    let writer = RuntimeStore::open(directory.path()).await.unwrap();
    store
        .register_project_checkout("project", "ssh", "/remote/project")
        .await
        .unwrap();
    let source = store
        .insert_workspace(workspace(
            "task",
            "ssh",
            "/remote/project",
            WorkspaceKind::Main,
        ))
        .await
        .unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let intent = WorkspaceRelocationIntent {
        workspace_id: source.id.clone(),
        to_project_checkout: false,
        destination_path: Some("/remote/worktrees/task".into()),
        branch: Some("topic".into()),
        replacement_branch: None,
        move_changes: false,
        shared_impact_confirmed: true,
    };
    let owned = store.clone();
    let relocation = id.clone();

    let stored = mutate_behind_another_writer(&writer, RENAME_PROJECT, async move {
        owned
            .begin_remote_workspace_relocation(&relocation, &source, intent)
            .await
    })
    .await
    .unwrap();

    assert_eq!(stored.id, id);
}

#[tokio::test]
async fn reading_checkouts_takes_no_writer_lock() {
    let (directory, store, _) = fixture().await;
    let writer = RuntimeStore::open(directory.path()).await.unwrap();
    store
        .register_project_checkout("project", "ssh", "/remote/project")
        .await
        .unwrap();
    let held = writer.pool().begin_with("BEGIN IMMEDIATE").await.unwrap();

    let checkouts = tokio::time::timeout(
        Duration::from_secs(4),
        store.list_project_checkouts("project"),
    )
    .await
    .expect("a read waited for the writer lock")
    .unwrap();

    assert_eq!(checkouts.len(), 1);
    held.rollback().await.unwrap();
}
