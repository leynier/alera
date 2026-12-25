//! Where a verb that starts work acts, when a satellite asks for it.
//!
//! Launching an agent, running a project's setup, cloning a repository and
//! queueing work for a coordinator all end in a program running on the host
//! that owns the checkout. A remote host starts that on itself only: the
//! desktop and the other hosts do not run things because a server asked.

use alera_core::runtime::RuntimeStore;
use serde_json::Value;

use crate::terminal_host::host_error::{HostError, HostResult};

/// How a payload names the host the work runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// `hostId`, already defaulted by `apply_origin`.
    Host,
    Workspace(&'static str),
    /// Tasks and runs filed under no workspace start no worker.
    TaskWorkspace(&'static str),
    Task(&'static str),
    Run(&'static str),
}

fn placement(request_type: &str) -> Option<Placement> {
    Some(match request_type {
        "workspace.createShared"
        | "workspace.createManaged"
        | "project.hosts.add"
        | "project.registerRemote"
        | "project.checkout.register" => Placement::Host,
        "workspace.handOff" | "workspace.handOn" => Placement::Workspace("id"),
        "agentProfile.launch" | "agentProfile.launchIdempotent" | "pullRequestWatch.start" => {
            Placement::Workspace("workspaceId")
        }
        "orchestration.agentSpawn" | "orchestration.run" => Placement::Workspace("workspace"),
        "orchestration.taskCreate" | "orchestration.taskCreateContracted" => {
            Placement::TaskWorkspace("workspace")
        }
        "orchestration.dispatch" => Placement::Task("task"),
        "orchestration.taskRecover" => Placement::Task("id"),
        "orchestration.planPropose" => Placement::Run("run"),
        _ => return None,
    })
}

/// Refuses work a satellite would start anywhere but on itself. Records that
/// do not exist are left to the handler, which names what is missing.
pub(super) async fn require_own_host(
    store: &RuntimeStore,
    origin_host_id: &str,
    request_type: &str,
    payload: &Value,
) -> HostResult<()> {
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    let workspace_id = match placement(request_type) {
        None => return Ok(()),
        Some(Placement::Host) => {
            let host_id = crate::ssh_remote::normalized_host_id(text("hostId"));
            return own_host(origin_host_id, &host_id, request_type);
        }
        Some(Placement::Workspace(key)) => match text(key) {
            Some(id) => id.to_string(),
            None => return Err(elsewhere(request_type)),
        },
        Some(Placement::TaskWorkspace(key)) => match text(key) {
            Some(id) => id.to_string(),
            None => return Ok(()),
        },
        Some(Placement::Task(key)) => {
            let Some(id) = text(key) else { return Ok(()) };
            match store
                .orchestration_task_by_id(id)
                .await
                .map_err(store_error)?
            {
                Some(task) => task.workspace_id,
                None => return Ok(()),
            }
        }
        Some(Placement::Run(key)) => {
            let Some(id) = text(key) else { return Ok(()) };
            match store
                .orchestration_coordinator_run_by_id(id)
                .await
                .map_err(store_error)?
            {
                Some(run) => run.workspace_id,
                None => return Ok(()),
            }
        }
    };
    match store
        .find_workspace(&workspace_id)
        .await
        .map_err(store_error)?
    {
        Some(workspace) => own_host(origin_host_id, &workspace.host_id, request_type),
        None => Ok(()),
    }
}

fn own_host(origin_host_id: &str, host_id: &str, request_type: &str) -> HostResult<()> {
    if host_id == origin_host_id && crate::ssh_remote::is_remote_host_id(Some(host_id)) {
        Ok(())
    } else {
        Err(elsewhere(request_type))
    }
}

fn elsewhere(request_type: &str) -> HostError {
    HostError::state(format!(
        "A remote host can only ask for {request_type} in its own workspaces. Run this command on the desktop instead."
    ))
}

fn store_error(error: anyhow::Error) -> HostError {
    HostError::from_anyhow(&error)
}

#[cfg(test)]
#[path = "hub_reverse_scope_tests.rs"]
mod tests;
