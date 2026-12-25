//! The orchestration records that belong to one remote host: those of its
//! workspaces and the mail of its terminals.

use anyhow::{bail, Result};

use super::super::RuntimeStore;

/// The host is always the first parameter.
macro_rules! own_workspaces {
    () => {
        "(SELECT id FROM workspaces WHERE hostId = ?1)"
    };
}
macro_rules! own_tasks {
    () => {
        concat!(
            "(SELECT id FROM orchestrationTasks WHERE workspace_id IN ",
            own_workspaces!(),
            ")"
        )
    };
}
macro_rules! own_runs {
    () => {
        concat!(
            "(SELECT id FROM orchestrationCoordinatorRuns WHERE workspace_id IN ",
            own_workspaces!(),
            ")"
        )
    };
}

impl RuntimeStore {
    /// [`Self::reset_orchestration_tasks`] for the workspaces of one host.
    /// Returns the coordinator runs it erased.
    pub async fn reset_orchestration_tasks_of_host(&self, host_id: &str) -> Result<Vec<String>> {
        let mut tx = self.pool().begin().await?;
        sqlx::query("UPDATE orchestrationBoardRevision SET revision = revision WHERE id = 1")
            .execute(&mut *tx)
            .await?;
        let active_workflow: bool = sqlx::query_scalar(concat!(
            "SELECT EXISTS(SELECT 1 FROM runLaunches l
            JOIN orchestrationDispatchContexts d ON d.id = l.dispatch_id
            WHERE d.status IN ('pending','awaiting_acceptance','dispatched','stalled')
              AND d.task_id IN ",
            own_tasks!(),
            ")"
        ))
        .bind(host_id)
        .fetch_one(&mut *tx)
        .await?;
        if active_workflow {
            bail!("settle active workflow workers before resetting orchestration");
        }
        let runs: Vec<String> = sqlx::query_scalar(concat!(
            "SELECT id FROM orchestrationCoordinatorRuns WHERE workspace_id IN ",
            own_workspaces!()
        ))
        .bind(host_id)
        .fetch_all(&mut *tx)
        .await?;
        // The tasks and runs go last, because the rest is found through them.
        for statement in [
            concat!(
                "DELETE FROM orchestrationDispatchContexts WHERE task_id IN ",
                own_tasks!()
            ),
            concat!(
                "DELETE FROM runGates WHERE task_id IN ",
                own_tasks!(),
                " OR (task_id IS NULL AND run_id IN ",
                own_runs!(),
                ")"
            ),
            concat!("DELETE FROM runEvents WHERE run_id IN ", own_runs!()),
            concat!(
                "DELETE FROM orchestrationTasks WHERE workspace_id IN ",
                own_workspaces!()
            ),
            concat!(
                "DELETE FROM orchestrationCoordinatorRuns WHERE workspace_id IN ",
                own_workspaces!()
            ),
        ] {
            sqlx::query(statement)
                .bind(host_id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(runs)
    }

    /// Erases the messages addressed to the terminals of one host.
    pub async fn reset_orchestration_messages_of_host(&self, host_id: &str) -> Result<()> {
        sqlx::query(concat!(
            "DELETE FROM orchestrationMessages WHERE to_handle IN (
                SELECT id FROM workspaceTabs WHERE workspaceId IN ",
            own_workspaces!(),
            " UNION SELECT json_extract(payloadJson, '$.terminalSessionId')
                FROM workspaceTabs WHERE workspaceId IN ",
            own_workspaces!(),
            ")"
        ))
        .bind(host_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    /// Whether `handle` coordinates or does work outside the workspaces of
    /// `host_id`. It tells whose a name is when no open terminal has it.
    pub async fn orchestration_handle_works_elsewhere(
        &self,
        handle: &str,
        host_id: &str,
    ) -> Result<bool> {
        Ok(sqlx::query_scalar(concat!(
            "SELECT EXISTS(
                SELECT 1 FROM orchestrationTasks WHERE coordinator_handle = ?2
                    AND workspace_id NOT IN ",
            own_workspaces!(),
            " UNION ALL SELECT 1 FROM orchestrationCoordinatorRuns WHERE coordinator_handle = ?2
                    AND workspace_id NOT IN ",
            own_workspaces!(),
            " UNION ALL SELECT 1 FROM orchestrationDispatchContexts WHERE assignee_handle = ?2
                    AND workspace_id NOT IN ",
            own_workspaces!(),
            ")"
        ))
        .bind(host_id)
        .bind(handle)
        .fetch_one(self.pool())
        .await?)
    }
}
