//! Which chats and workspaces a satellite may act on through its hub.

use serde_json::{json, Value};

use super::agent_chat_remote::RemoteChatRouter;
use super::chat_orchestration::{OrchestrationRequest, ParsedTarget};
use crate::terminal_host::host_error::{HostError, HostResult};

/// A remote host starts, configures and answers agents in its own workspaces
/// only: what those run would otherwise run on the desktop, or on another host,
/// because a server asked. A chat may still write to a chat elsewhere, as one
/// agent to another; a server without a chat would write as a person, so it may
/// not. The bound identity does not widen any of this, because the server that
/// runs the chat holds its credential.
pub(super) async fn require_own_host(
    router: &RemoteChatRouter,
    host_id: &str,
    verb: &str,
    payload: &Value,
    from_chat: bool,
) -> HostResult<()> {
    let target = match OrchestrationRequest::parse(verb, payload)? {
        OrchestrationRequest::Delegate(input) => input.target,
        OrchestrationRequest::Respond { chat_id, .. }
        | OrchestrationRequest::Configure { chat_id, .. } => ParsedTarget::Chat { chat_id },
        OrchestrationRequest::Send(input) if !from_chat => ParsedTarget::Chat {
            chat_id: input.chat_id,
        },
        // A chat only stops its own descendants; the service checks that.
        OrchestrationRequest::Interrupt { chat_id, .. } if !from_chat => {
            ParsedTarget::Chat { chat_id }
        }
        OrchestrationRequest::Cancel { task_id, .. } if !from_chat => {
            let task = router
                .store
                .chat_orchestration_task(&task_id)
                .await
                .map_err(|error| HostError::from_anyhow(&error))?;
            match task {
                Some(task) => ParsedTarget::Workspace {
                    workspace_id: task.workspace_id.ok_or_else(another_host)?,
                },
                // An unknown task is the service's to report.
                None => return Ok(()),
            }
        }
        _ => return Ok(()),
    };
    let workspace_id = match target {
        ParsedTarget::NewWorkspace(workspace) => {
            return if workspace.spec.host_id == host_id {
                Ok(())
            } else {
                Err(another_host())
            };
        }
        ParsedTarget::Workspace { workspace_id } => Some(workspace_id),
        ParsedTarget::Chat { chat_id } => router.chat_workspace(&chat_id).await?,
    };
    // An unknown chat is the service's to report.
    let Some(workspace_id) = workspace_id else {
        return Ok(());
    };
    if router.remote_workspace(&workspace_id).await?.as_deref() == Some(host_id) {
        Ok(())
    } else {
        Err(another_host())
    }
}

fn another_host() -> HostError {
    HostError::conflict(
        "chat_scope_denied",
        "A remote host can only start or steer agents in its own workspaces. Do this on the desktop instead.",
        json!({}),
    )
}
