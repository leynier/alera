use std::collections::HashMap;
use std::time::Duration;

use super::super::actor_test_harness::test_actor;
use super::super::chat_orchestration::test_support::TestHarness;
use super::*;

/// Every removal deletes or archives the chat records before its effect runs.
#[tokio::test]
async fn removing_a_workspace_its_project_or_its_tabs_stops_the_running_chats() {
    for removal in ["workspace", "project", "projectWorkspaces", "tabs"] {
        let harness = TestHarness::new().await;
        let store = harness.store.clone();
        let chat_id = harness.create_chat("ws-a", "approval-required").await;
        harness.send_human(&chat_id, "first", "Keep working").await;
        harness.control(&chat_id).await.wait_turns(1).await;
        let root = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&root, HashMap::new(), HashMap::new()).await;
        actor.agent_chat_runtime = Some(harness.runtime.clone());

        let workspace_id = "ws-a".to_string();
        let project_id = "project-a".to_string();
        let workspace_ids = vec![workspace_id.clone()];
        let effect = match removal {
            "workspace" => {
                store.remove_workspace("ws-a", true).await.unwrap();
                RuntimeMutationEffect::WorkspaceRemoved { workspace_id }
            }
            "project" => {
                store.remove_project("project-a").await.unwrap();
                RuntimeMutationEffect::ProjectRemoved {
                    project_id,
                    workspace_ids,
                }
            }
            "projectWorkspaces" => {
                store
                    .remove_workspaces_for_project("project-a")
                    .await
                    .unwrap();
                RuntimeMutationEffect::ProjectWorkspacesRemoved {
                    project_id,
                    workspace_ids,
                }
            }
            _ => {
                store.remove_workspace_tabs("ws-a").await.unwrap();
                RuntimeMutationEffect::WorkspaceTabsRemoved { workspace_id }
            }
        };
        assert!(harness.runtime.activity().has_live(), "{removal}");
        actor.apply_runtime_mutation_effect(effect).await;

        let activity = harness.runtime.activity();
        tokio::time::timeout(Duration::from_secs(5), async {
            while activity.has_live() || activity.has_busy() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the agent kept running after the {removal} removal"));
    }
}

#[tokio::test]
async fn removing_one_workspace_leaves_the_chats_of_another_running() {
    let harness = TestHarness::new().await;
    let chat_id = harness.create_chat("ws-a", "approval-required").await;
    harness.send_human(&chat_id, "first", "Keep working").await;
    harness.control(&chat_id).await.wait_turns(1).await;
    let root = tempfile::tempdir().unwrap();
    let mut actor = test_actor(&root, HashMap::new(), HashMap::new()).await;
    actor.agent_chat_runtime = Some(harness.runtime.clone());

    harness.store.remove_workspace("ws-b", true).await.unwrap();
    actor
        .apply_runtime_mutation_effect(RuntimeMutationEffect::WorkspaceRemoved {
            workspace_id: "ws-b".into(),
        })
        .await;

    assert!(harness.runtime.activity().has_live());
    assert!(harness
        .store
        .agent_chat(&chat_id)
        .await
        .unwrap()
        .is_some_and(|chat| !chat.archived));
}
