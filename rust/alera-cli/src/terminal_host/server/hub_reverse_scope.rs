//! Where a verb that starts work acts, when a satellite asks for it.
//!
//! Launching an agent, running a project's setup, cloning a repository and
//! queueing work for a coordinator all end in a program running on the host
//! that owns the checkout. A remote host starts that on itself only: the
//! desktop and the other hosts do not run things because a server asked, and
//! it does not stop, gate, put to sleep or take over what runs there either, nor
//! take the messages of its terminals. `orchestration.reset` is not here: its
//! handler erases only what belongs to the asking host. A terminal it
//! names is held to the same rule: tasks reach the terminal that coordinates
//! them, so naming one elsewhere would hand it the work.

use alera_core::runtime::RuntimeStore;
use serde_json::Value;

use crate::terminal_host::host_error::{HostError, HostResult};

/// How a payload names the host the work runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placement {
    /// `hostId`, already defaulted by `apply_origin`.
    Host,
    Workspace(&'static str),
    Task(&'static str),
    Run(&'static str),
    Dispatch(&'static str),
    Terminal(&'static str),
}

fn placement(request_type: &str, payload: &Value) -> Option<Placement> {
    Some(match request_type {
        "workspace.createShared"
        | "workspace.createManaged"
        | "project.hosts.add"
        | "project.registerRemote"
        | "project.checkout.register" => Placement::Host,
        "workspace.handOff" | "workspace.handOn" => Placement::Workspace("id"),
        "agentProfile.launch"
        | "agentProfile.launchIdempotent"
        | "pullRequestWatch.start"
        | "workspace.archive"
        | "workspace.sleep" => Placement::Workspace("workspaceId"),
        // A task filed under no workspace joins the next run its coordinator
        // starts, wherever that is.
        "orchestration.agentSpawn"
        | "orchestration.run"
        | "orchestration.taskCreate"
        | "orchestration.taskCreateContracted"
        | "orchestration.terminalPrune" => Placement::Workspace("workspace"),
        "orchestration.dispatch" | "orchestration.gateCreate" => Placement::Task("task"),
        "orchestration.taskRecover" | "orchestration.taskCancel" => Placement::Task("id"),
        "orchestration.dispatchInterrupt" => Placement::Dispatch("id"),
        "orchestration.planPropose" => Placement::Run("run"),
        "orchestration.runStop" => Placement::Run("id"),
        "orchestration.transferCoordinator"
            if payload.get("run").is_some_and(|run| !run.is_null()) =>
        {
            Placement::Run("run")
        }
        "orchestration.transferCoordinator" => Placement::Task("task"),
        "orchestration.agentSpawnTimeout" => Placement::Terminal("terminal"),
        // Everything but `all`, which only looks, marks what it returns as read.
        "orchestration.check" if payload.get("all").and_then(Value::as_bool) != Some(true) => {
            Placement::Terminal("terminal")
        }
        _ => return None,
    })
}

/// The terminals a payload names as coordinator, sender or worker.
fn terminal_fields(request_type: &str) -> &'static [&'static str] {
    match request_type {
        "orchestration.taskCreate" | "orchestration.taskCreateContracted" => {
            &["coordinator", "createdBy"]
        }
        "orchestration.agentSpawn" => &["from", "terminal"],
        "orchestration.dispatch" => &["from", "to"],
        "orchestration.run" => &["from"],
        "orchestration.transferCoordinator" => &["to"],
        _ => &[],
    }
}

/// Every terminal a scoped request names. The hub looks these up among its live
/// sessions too, because a session may have no stored tab.
pub(super) fn named_terminals<'a>(request_type: &str, payload: &'a Value) -> Vec<&'a str> {
    let placed = match placement(request_type, payload) {
        Some(Placement::Terminal(key)) => Some(key),
        _ => None,
    };
    terminal_fields(request_type)
        .iter()
        .copied()
        .chain(placed)
        .filter_map(|key| payload.get(key).and_then(Value::as_str).map(str::trim))
        .collect()
}

/// Refuses work a satellite would start or steer anywhere but on itself. A
/// task, run or dispatch that does not exist is left to the handler, which
/// names what is missing; one that is not filed under a workspace of the
/// asking host is not its to touch.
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
    let Some(placement) = placement(request_type, payload) else {
        return Ok(());
    };
    for field in terminal_fields(request_type) {
        let Some(handle) = text(field) else { continue };
        match terminal_workspace(store, handle).await? {
            Some(workspace_id) => {
                own_workspace(store, origin_host_id, &workspace_id, request_type).await?
            }
            // A run adopts the unfiled tasks of whoever starts it, and a name
            // that is no terminal may be the desktop's.
            None if request_type == "orchestration.run" => return Err(elsewhere(request_type)),
            None => {}
        }
    }
    let named = |key: &str| text(key).ok_or_else(|| elsewhere(request_type));
    let workspace_id = match placement {
        Placement::Host => {
            let host_id = crate::ssh_remote::normalized_host_id(text("hostId"));
            return own_host(origin_host_id, &host_id, request_type);
        }
        Placement::Workspace(key) => Some(named(key)?.to_string()),
        Placement::Task(key) => store
            .orchestration_task_by_id(named(key)?)
            .await
            .map_err(store_error)?
            .map(|task| task.workspace_id),
        Placement::Run(key) => store
            .orchestration_coordinator_run_by_id(named(key)?)
            .await
            .map_err(store_error)?
            .map(|run| run.workspace_id),
        Placement::Dispatch(key) => store
            .orchestration_dispatch_by_id(named(key)?)
            .await
            .map_err(store_error)?
            .map(|dispatch| dispatch.workspace_id),
        Placement::Terminal(key) => {
            let handle = named(key)?;
            let workspace_id = terminal_workspace(store, handle).await?;
            // A terminal the host opened by itself has no tab here, and neither
            // has a closed one or a bare name that coordinates for the desktop.
            if workspace_id.is_none()
                && store
                    .orchestration_handle_works_elsewhere(handle, origin_host_id)
                    .await
                    .map_err(store_error)?
            {
                return Err(elsewhere(request_type));
            }
            workspace_id
        }
    };
    match workspace_id {
        Some(workspace_id) => {
            own_workspace(store, origin_host_id, &workspace_id, request_type).await
        }
        None => Ok(()),
    }
}

/// The workspace of the terminal `handle` names, by session or tab.
async fn terminal_workspace(store: &RuntimeStore, handle: &str) -> HostResult<Option<String>> {
    if let Some(tab) = store
        .find_workspace_tab(handle)
        .await
        .map_err(store_error)?
    {
        return Ok(Some(tab.workspace_id));
    }
    let tabs = store.list_all_workspace_tabs().await.map_err(store_error)?;
    Ok(tabs
        .into_iter()
        .find(|tab| super::requests::terminal_session_id_from_tab(tab).as_deref() == Some(handle))
        .map(|tab| tab.workspace_id))
}

async fn own_workspace(
    store: &RuntimeStore,
    origin_host_id: &str,
    workspace_id: &str,
    request_type: &str,
) -> HostResult<()> {
    match store
        .find_workspace(workspace_id)
        .await
        .map_err(store_error)?
    {
        Some(workspace) => own_host(origin_host_id, &workspace.host_id, request_type),
        None => Err(elsewhere(request_type)),
    }
}

fn own_host(origin_host_id: &str, host_id: &str, request_type: &str) -> HostResult<()> {
    if host_id == origin_host_id && crate::ssh_remote::is_remote_host_id(Some(host_id)) {
        Ok(())
    } else {
        Err(elsewhere(request_type))
    }
}

pub(super) fn elsewhere(request_type: &str) -> HostError {
    let hint = match request_type {
        "orchestration.check" => " To look at the messages without taking them, use --all; it answers at once and never waits.",
        _ => "",
    };
    HostError::state(format!(
        "A remote host can only ask for {request_type} in its own workspaces. Run this command on the desktop instead.{hint}"
    ))
}

fn store_error(error: anyhow::Error) -> HostError {
    HostError::from_anyhow(&error)
}

#[cfg(test)]
#[path = "hub_reverse_scope_tests.rs"]
mod tests;
