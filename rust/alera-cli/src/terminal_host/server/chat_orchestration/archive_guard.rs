//! A chat that still runs delegated tasks is not archived: its children
//! would keep running with no parent to report to (after T3 Code
//! `ac1cb9232d`). The person stops the chat or cancels the tasks first.

use serde_json::json;

use crate::terminal_host::host_error::{HostError, HostResult};

use super::service::ChatOrchestrationService;
use super::task_not_found::{open_tasks_of, task_list};

impl ChatOrchestrationService {
    /// Fails with `delegatedTasksRunning`, naming the tasks, while `chat_id`
    /// owns unsettled delegated tasks.
    pub(crate) async fn require_no_running_delegated_tasks(&self, chat_id: &str) -> HostResult<()> {
        let open = open_tasks_of(&self.store, chat_id).await;
        if open.is_empty() {
            return Ok(());
        }
        let task_ids: Vec<&str> = open.iter().map(|task| task.task_id.as_str()).collect();
        Err(HostError::conflict(
            "delegatedTasksRunning",
            format!(
                "This chat still runs delegated tasks: {}. Stop the chat or cancel those tasks before archiving it.",
                task_list(&open)
            ),
            json!({"taskIds": task_ids}),
        ))
    }
}
