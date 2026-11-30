//! Typed task results. A task asked for one carries its JSON Schema in
//! `launchOptions.outputSchema`; the child submits a value the host already
//! validated, kept in `outputJson`. Submitting moves no revision, so a wake
//! cohort that froze the task still reads it.

use anyhow::Result;
use chrono::Utc;
use serde_json::Value;

use super::super::chat_orchestration_models::{
    ChatOrchestrationTask, CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES,
};
use super::super::chat_orchestration_rows::{
    invalid, require_id, require_task_in, task_from_row, TASK_COLUMNS,
};
use super::super::{format_timestamp, RuntimeStore};

const ASKS_FOR_OUTPUT: &str = "json_extract(launchOptionsJson, '$.outputSchema') IS NOT NULL";
/// A cancelled or stopped task takes no output; a completed one still owes
/// it until it has one.
const TAKES_OUTPUT: &str = "(status IN ('preparing', 'running', 'needs_input') \
     OR (status = 'completed' AND outputJson IS NULL))";

impl RuntimeStore {
    /// The task an output from `child_chat_id` answers: its newest open task
    /// that asked for one, else its newest completed task still owing one.
    pub async fn chat_orchestration_output_task(
        &self,
        child_chat_id: &str,
    ) -> Result<Option<ChatOrchestrationTask>> {
        require_id("childChatId", child_chat_id)?;
        let row = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT {TASK_COLUMNS} FROM chatOrchestrationTasks \
             WHERE childChatId = ? AND {ASKS_FOR_OUTPUT} AND {TAKES_OUTPUT} \
             ORDER BY status = 'completed', sequence DESC LIMIT 1"
        )))
        .bind(child_chat_id)
        .fetch_optional(self.pool())
        .await?;
        row.as_ref().map(task_from_row).transpose()
    }

    /// Stores a validated output while the task still takes one; `None`
    /// when it no longer does (it was cancelled, failed, or already answered
    /// after completing).
    pub async fn submit_chat_orchestration_output(
        &self,
        task_id: &str,
        output: &Value,
    ) -> Result<Option<ChatOrchestrationTask>> {
        require_id("taskId", task_id)?;
        let json = serde_json::to_string(output)?;
        if json.len() > CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES {
            return Err(invalid(format!(
                "output exceeds {CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES} bytes"
            )));
        }
        let now = format_timestamp(Utc::now());
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let updated = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE chatOrchestrationTasks SET outputJson = ?, outputSubmittedAt = ?, \
             updatedAt = ? WHERE taskId = ? AND {ASKS_FOR_OUTPUT} AND {TAKES_OUTPUT}"
        )))
        .bind(&json)
        .bind(&now)
        .bind(&now)
        .bind(task_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        let task = require_task_in(&mut tx, task_id).await?;
        tx.commit().await?;
        Ok((updated > 0).then_some(task))
    }
}

#[cfg(test)]
#[path = "chat_orchestration_output_tests.rs"]
mod tests;
