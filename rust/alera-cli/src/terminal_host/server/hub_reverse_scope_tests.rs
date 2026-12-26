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
        // The session id is not always the tab id.
        let tab = serde_json::from_value(json!({
            "id": format!("tab-{host_id}"), "workspaceId": id, "kind": "terminal", "title": "t",
            "createdAt": now, "updatedAt": now,
            "payload": {"terminalSessionId": format!("terminal-{host_id}")}
        }))
        .unwrap();
        store.upsert_workspace_tab(tab).await.unwrap();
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
        ("workspace.sleep", "workspaceId"),
        ("workspace.archive", "workspaceId"),
        ("orchestration.agentSpawn", "workspace"),
        ("orchestration.run", "workspace"),
        ("orchestration.terminalPrune", "workspace"),
        ("orchestration.taskCreate", "workspace"),
        ("orchestration.taskCreateContracted", "workspace"),
        ("workspace.handOff", "id"),
        ("workspace.handOn", "id"),
    ] {
        assert!(
            admitted(&store, verb, json!({key: "on-lab"})).await,
            "{verb}"
        );
        for elsewhere in [
            "on-local",
            "on-other",
            " on-local ",
            "global",
            "unknown",
            "",
        ] {
            assert!(
                !admitted(&store, verb, json!({key: elsewhere})).await,
                "{verb} in {elsewhere}"
            );
        }
    }
    assert!(!admitted(&store, "agentProfile.launch", json!({})).await);
}

/// The next run of a coordinator adopts its tasks that have no workspace, so
/// such a task would reach a worker of the desktop.
#[tokio::test]
async fn a_task_without_a_workspace_is_refused() {
    let (_root, store) = store().await;
    for verb in [
        "orchestration.taskCreate",
        "orchestration.taskCreateContracted",
    ] {
        for payload in [
            json!({"spec": "x"}),
            json!({"spec": "x", "coordinator": "terminal-local"}),
            json!({"spec": "x", "coordinator": "terminal-local", "workspace": "global"}),
            json!({"spec": "x", "coordinator": "terminal-local", "workspace": null}),
        ] {
            assert!(!admitted(&store, verb, payload.clone()).await, "{payload}");
        }
    }
    let unfiled = task(&store, "global").await;
    for verb in ["orchestration.dispatch", "orchestration.gateCreate"] {
        assert!(!admitted(&store, verb, json!({"task": unfiled})).await);
    }
}

#[tokio::test]
async fn terminals_of_the_desktop_are_never_named_as_coordinator_or_worker() {
    let (_root, store) = store().await;
    let own = task(&store, "on-lab").await;
    let start = |extra: Value| {
        let mut payload = json!({"workspace": "on-lab", "task": own});
        payload
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        payload
    };
    for (verb, field) in [
        ("orchestration.taskCreate", "coordinator"),
        ("orchestration.taskCreate", "createdBy"),
        ("orchestration.taskCreateContracted", "coordinator"),
        ("orchestration.agentSpawn", "from"),
        ("orchestration.agentSpawn", "terminal"),
        ("orchestration.dispatch", "to"),
        ("orchestration.dispatch", "from"),
        ("orchestration.run", "from"),
        ("orchestration.transferCoordinator", "to"),
        ("orchestration.agentSpawnTimeout", "terminal"),
    ] {
        for own_terminal in ["terminal-lab", "tab-lab"] {
            assert!(
                admitted(&store, verb, start(json!({field: own_terminal}))).await,
                "{verb} {field}"
            );
        }
        for elsewhere in ["terminal-local", "tab-local", "terminal-other"] {
            assert!(
                !admitted(&store, verb, start(json!({field: elsewhere}))).await,
                "{verb} {field} {elsewhere}"
            );
        }
    }
    // A run adopts what its coordinator left unfiled, so a bare name could
    // take tasks of the desktop.
    assert!(!admitted(&store, "orchestration.run", start(json!({"from": "coord"}))).await);
    assert!(
        admitted(
            &store,
            "orchestration.taskCreate",
            start(json!({"coordinator": "coord"}))
        )
        .await
    );
}

#[tokio::test]
async fn work_of_the_desktop_is_not_stopped_gated_or_taken_over() {
    let (_root, store) = store().await;
    for (workspace_id, expected) in [("on-lab", true), ("on-local", false), ("on-other", false)] {
        let task = task(&store, workspace_id).await;
        let run = store
            .create_scoped_orchestration_coordinator_run("spec", None, 1000, workspace_id, 1)
            .await
            .unwrap();
        let dispatch = store
            .create_scoped_orchestration_dispatch(
                &task,
                &format!("worker-{workspace_id}"),
                None,
                workspace_id,
                "coord",
                None,
                "keep-open",
            )
            .await
            .unwrap();
        for (verb, payload) in [
            (
                "orchestration.taskCancel",
                json!({"id": task, "force": true}),
            ),
            ("orchestration.gateCreate", json!({"task": task})),
            (
                "orchestration.dispatchInterrupt",
                json!({"id": dispatch.id, "force": true}),
            ),
            (
                "orchestration.runStop",
                json!({"id": run.id, "force": true}),
            ),
            (
                "orchestration.transferCoordinator",
                json!({"task": task, "run": null}),
            ),
            ("orchestration.transferCoordinator", json!({"run": run.id})),
        ] {
            assert_eq!(
                admitted(&store, verb, payload.clone()).await,
                expected,
                "{verb} {payload} in {workspace_id}"
            );
        }
    }
    assert!(
        !admitted(&store, "orchestration.runStop", json!({"force": true})).await,
        "without an id it stops the only active run"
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

#[tokio::test]
async fn only_the_messages_of_its_own_terminals_are_taken() {
    let (_root, store) = store().await;
    let desktop = task(&store, "on-local").await;
    store
        .create_scoped_orchestration_dispatch(
            &desktop,
            "closed-worker",
            None,
            "on-local",
            "coord",
            None,
            "keep-open",
        )
        .await
        .unwrap();
    for (terminal, expected) in [
        ("terminal-lab", true),
        ("tab-lab", true),
        ("opened-on-lab", true),
        ("terminal-local", false),
        ("tab-local", false),
        ("terminal-other", false),
        ("coord", false),
        ("closed-worker", false),
    ] {
        for options in [json!({}), json!({"wait": true}), json!({"all": false})] {
            let mut payload = json!({"terminal": terminal});
            payload
                .as_object_mut()
                .unwrap()
                .extend(options.as_object().unwrap().clone());
            assert_eq!(
                admitted(&store, "orchestration.check", payload.clone()).await,
                expected,
                "{payload}"
            );
        }
        assert!(
            admitted(
                &store,
                "orchestration.check",
                json!({"terminal": terminal, "all": true})
            )
            .await,
            "looking takes nothing"
        );
    }
}

#[tokio::test]
async fn a_reset_erases_only_what_belongs_to_the_asking_host() {
    let (root, store) = store().await;
    let mut actor =
        super::super::actor_test_harness::test_actor(&root, Default::default(), Default::default())
            .await;
    actor.runtime_store = store.clone();
    let mut kept = Vec::new();
    for host_id in ["lab", "local", "other"] {
        let workspace_id = format!("on-{host_id}");
        let task = task(&store, &workspace_id).await;
        let run = store
            .create_scoped_orchestration_coordinator_run("spec", None, 1000, &workspace_id, 1)
            .await
            .unwrap();
        let dispatch = store
            .create_scoped_orchestration_dispatch(
                &task,
                &format!("terminal-{host_id}"),
                None,
                &workspace_id,
                "coord",
                None,
                "keep-open",
            )
            .await
            .unwrap();
        store
            .insert_orchestration_message(alera_core::runtime::NewOrchestrationMessage {
                from_handle: "terminal-local".into(),
                to_handle: format!("terminal-{host_id}"),
                subject: "hello".into(),
                ..Default::default()
            })
            .await
            .unwrap();
        kept.push((host_id, task, run.id, dispatch.id));
    }
    let payload = super::super::hub_reverse_policy::apply_origin(
        "orchestration.reset",
        json!({"originHostId": "local"}),
        "lab",
    );
    actor.orchestration_reset(&payload).await.unwrap();
    for (host_id, task, run, dispatch) in kept {
        let stays = host_id != "lab";
        let found = [
            store
                .orchestration_task_by_id(&task)
                .await
                .unwrap()
                .is_some(),
            store
                .orchestration_coordinator_run_by_id(&run)
                .await
                .unwrap()
                .is_some(),
            store
                .orchestration_dispatch_by_id(&dispatch)
                .await
                .unwrap()
                .is_some(),
            !store
                .all_orchestration_messages_for_handle(&format!("terminal-{host_id}"), None, 10)
                .await
                .unwrap()
                .is_empty(),
        ];
        assert_eq!(found, [stays; 4], "{host_id}");
    }
    actor.orchestration_reset(&json!({})).await.unwrap();
    assert!(store
        .list_orchestration_tasks(None)
        .await
        .unwrap()
        .is_empty());
}
