//! A task id that names no task. A bound agent that got an id wrong is told
//! which of its delegated tasks are still open, so it can retry with a real
//! one instead of guessing (after T3 Code `f10e1eb382`).

use alera_core::runtime::{
    ChatOrchestrationTask, ChatOrchestrationTaskFilter, ChatOrchestrationTaskStatus, RuntimeStore,
};
use serde_json::json;

use crate::terminal_host::host_error::{HostError, HostResult};

use super::authorization::OrchestrationCaller;

/// The most open tasks the error names.
const MAX_LISTED_TASKS: usize = 10;

const OPEN_STATUSES: [ChatOrchestrationTaskStatus; 4] = [
    ChatOrchestrationTaskStatus::Preparing,
    ChatOrchestrationTaskStatus::Running,
    ChatOrchestrationTaskStatus::NeedsInput,
    ChatOrchestrationTaskStatus::CancelRequested,
];

/// Reads `task_id`, or fails with `task_not_found` naming the caller's open
/// tasks.
pub(crate) async fn require_task(
    store: &RuntimeStore,
    caller: &OrchestrationCaller,
    task_id: &str,
) -> HostResult<ChatOrchestrationTask> {
    match store
        .chat_orchestration_task(task_id)
        .await
        .map_err(|error| HostError::state(error.to_string()))?
    {
        Some(task) => Ok(task),
        None => Err(task_not_found(store, caller, task_id).await),
    }
}

/// `task_not_found` for `task_id`. A bound caller's message lists the open
/// tasks its chat delegated, at most [MAX_LISTED_TASKS].
pub(crate) async fn task_not_found(
    store: &RuntimeStore,
    caller: &OrchestrationCaller,
    task_id: &str,
) -> HostError {
    let Some(bound) = &caller.bound else {
        return HostError::conflict("task_not_found", "Task not found.", json!({}));
    };
    let open = open_tasks_of(store, &bound.chat_id).await;
    HostError::conflict(
        "task_not_found",
        not_found_message(task_id, &open),
        json!({}),
    )
}

/// The open tasks `chat_id` delegated, newest first, one more than
/// [MAX_LISTED_TASKS] so a caller can tell there are more.
pub(super) async fn open_tasks_of(
    store: &RuntimeStore,
    chat_id: &str,
) -> Vec<ChatOrchestrationTask> {
    store
        .list_chat_orchestration_tasks(&ChatOrchestrationTaskFilter {
            parent_chat_id: Some(chat_id.to_owned()),
            root_chat_id: None,
            child_chat_id: None,
            project_id: None,
            workspace_id: None,
            host_id: None,
            parent_task_id: None,
            root_task_id: None,
            caller_scope: None,
            statuses: OPEN_STATUSES.to_vec(),
            attention: None,
            before_sequence: None,
            limit: Some(MAX_LISTED_TASKS as i64 + 1),
        })
        .await
        .map(|page| page.tasks)
        .unwrap_or_default()
}

/// `id (title), …` for at most [MAX_LISTED_TASKS] tasks, then ` and more`.
pub(super) fn task_list(open: &[ChatOrchestrationTask]) -> String {
    let listed = open
        .iter()
        .take(MAX_LISTED_TASKS)
        .map(|task| match task.title.as_deref().map(str::trim) {
            Some(title) if !title.is_empty() => {
                let title = title.lines().next().unwrap_or(title);
                format!("{} ({title})", task.task_id)
            }
            _ => task.task_id.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let more = if open.len() > MAX_LISTED_TASKS {
        " and more"
    } else {
        ""
    };
    format!("{listed}{more}")
}

fn not_found_message(task_id: &str, open: &[ChatOrchestrationTask]) -> String {
    if open.is_empty() {
        return format!(
            "No delegated task with id {task_id} exists. This chat has no open delegated tasks."
        );
    }
    format!(
        "No delegated task with id {task_id} exists. Open delegated tasks of this chat: {}.",
        task_list(open)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_says_when_nothing_is_open() {
        assert_eq!(
            not_found_message("t-1", &[]),
            "No delegated task with id t-1 exists. This chat has no open delegated tasks."
        );
    }
}
