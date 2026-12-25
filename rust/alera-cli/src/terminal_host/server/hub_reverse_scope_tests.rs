use alera_core::runtime::{NewOrchestrationTask, Project, SshTarget, Workspace};
use serde_json::json;

use super::*;

async fn store() -> (tempfile::TempDir, RuntimeStore) {
    let root = tempfile::tempdir().unwrap();
    let store = RuntimeStore::open(root.path()).await.unwrap();
    let now = "2026-07-19T00:00:00Z";
    for id in ["lab", "other"] {
        let target: SshTarget = serde_json::from_value(json!({
            "id": id, "alias": id, "host": id, "port": 22, "username": "dev",
            "platform": "linux", "authKind": "agent", "installDir": "/opt/alera", "createdAt": now, "updatedAt": now
        }))
        .unwrap();
        store.upsert_ssh_target(target).await.unwrap();
    }
    let project: Project = serde_json::from_value(json!({
        "id": "p1", "name": "p1", "repoPath": "/desktop/p1", "createdAt": now, "updatedAt": now,
        "kind": "gitRepository"
    }))
    .unwrap();
    store.upsert_project(project).await.unwrap();
    for host_id in ["local", "lab", "other"] {
        let id = format!("on-{host_id}");
        let workspace: Workspace = serde_json::from_value(json!({
            "id": id, "instanceId": id, "hostId": host_id, "projectId": "p1", "name": id,
            "branch": id, "path": format!("/checkouts/{id}"), "createdAt": now, "updatedAt": now,
            "kind": "linked", "status": "active", "sourceBranch": null,
            "reusesExistingBranch": false, "parentWorkspaceId": null
        }))
        .unwrap();
        store.upsert_workspace(workspace).await.unwrap();
    }
    (root, store)
}

async fn task(store: &RuntimeStore, workspace_id: &str) -> String {
    store
        .create_orchestration_task(NewOrchestrationTask {
            spec: "work".into(),
            task_title: None,
            display_name: None,
            deps: vec![],
            parent_id: None,
            created_by_terminal_handle: None,
            run_id: None,
            workspace_id: workspace_id.into(),
            coordinator_handle: "coord".into(),
            result_schema: None,
        })
        .await
        .unwrap()
        .id
}

async fn admitted(store: &RuntimeStore, verb: &str, payload: Value) -> bool {
    match require_own_host(store, "lab", verb, &payload).await {
        Ok(()) => true,
        Err(error) => {
            let message = error.wire_message();
            assert!(message.contains(verb), "{message}");
            assert!(message.contains("on the desktop"), "{message}");
            false
        }
    }
}

#[tokio::test]
async fn work_named_by_workspace_starts_on_the_asking_host_only() {
    let (_root, store) = store().await;
    for (verb, key) in [
        ("agentProfile.launch", "workspaceId"),
        ("agentProfile.launchIdempotent", "workspaceId"),
        ("pullRequestWatch.start", "workspaceId"),
        ("orchestration.agentSpawn", "workspace"),
        ("orchestration.run", "workspace"),
        ("orchestration.taskCreate", "workspace"),
        ("orchestration.taskCreateContracted", "workspace"),
        ("workspace.handOff", "id"),
        ("workspace.handOn", "id"),
    ] {
        assert!(
            admitted(&store, verb, json!({key: "on-lab"})).await,
            "{verb}"
        );
        for elsewhere in ["on-local", "on-other", " on-local "] {
            assert!(
                !admitted(&store, verb, json!({key: elsewhere})).await,
                "{verb} in {elsewhere}"
            );
        }
    }
    assert!(!admitted(&store, "agentProfile.launch", json!({})).await);
    assert!(
        admitted(&store, "orchestration.taskCreate", json!({"spec": "x"})).await,
        "a task filed under no workspace starts no worker"
    );
}

#[tokio::test]
async fn work_named_by_task_or_run_follows_its_workspace() {
    let (_root, store) = store().await;
    let own = task(&store, "on-lab").await;
    let desktop = task(&store, "on-local").await;
    assert!(admitted(&store, "orchestration.dispatch", json!({"task": own})).await);
    assert!(!admitted(&store, "orchestration.dispatch", json!({"task": desktop})).await);
    assert!(admitted(&store, "orchestration.taskRecover", json!({"id": own})).await);
    assert!(!admitted(&store, "orchestration.taskRecover", json!({"id": desktop})).await);

    for (workspace_id, expected) in [("on-lab", true), ("on-local", false)] {
        let run = store
            .create_scoped_orchestration_coordinator_run(
                "spec",
                Some("coord"),
                1000,
                workspace_id,
                1,
            )
            .await
            .unwrap();
        assert_eq!(
            admitted(&store, "orchestration.planPropose", json!({"run": run.id})).await,
            expected,
            "{workspace_id}"
        );
    }
}

#[tokio::test]
async fn checkouts_are_placed_on_the_asking_host_only() {
    let (_root, store) = store().await;
    for verb in [
        "workspace.createShared",
        "workspace.createManaged",
        "project.hosts.add",
        "project.registerRemote",
        "project.checkout.register",
    ] {
        assert!(
            admitted(&store, verb, json!({"hostId": "lab"})).await,
            "{verb}"
        );
        for host_id in [json!("local"), json!("other"), json!(null), json!(" ")] {
            assert!(
                !admitted(&store, verb, json!({"hostId": host_id})).await,
                "{verb} on {host_id}"
            );
        }
    }
}

#[tokio::test]
async fn records_are_read_and_edited_wherever_they_are() {
    let (_root, store) = store().await;
    for verb in ["workspace.find", "workspace.rename", "workspace.remove"] {
        assert!(
            admitted(&store, verb, json!({"id": "on-local"})).await,
            "{verb}"
        );
    }
}
