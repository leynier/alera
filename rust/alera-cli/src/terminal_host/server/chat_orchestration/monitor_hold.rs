//! Holds a task whose child turn completed while the child still works:
//! background work, a native sub-agent, an open request or queued message,
//! or tasks the child delegated that will wake it. A continuation turn moves
//! the task's head along; any other turn ends the chain. The task settles
//! from its head once the child stayed quiet for `SETTLE_QUIET`.

use std::time::Duration;

use alera_core::runtime::{
    ChatOrchestrationNotify, ChatOrchestrationTask, ChatOrchestrationTaskFilter,
    ChatOrchestrationTaskStatus,
};
use serde_json::Value;
use tokio::time::Instant;

use super::continuation::{
    answers_question_of, child_leftover_work, is_continuation, next_turn_after,
    recorded_leftover_work,
};
use super::monitor_wakes::TASK_POLL;
use super::service::ChatOrchestrationService;

/// How long a child must stay without leftover work, with its cursor
/// unchanged, before a held task settles.
pub(super) const SETTLE_QUIET: Duration = Duration::from_millis(500);

pub(super) enum HoldStep {
    /// The head moved to a continuation turn.
    Advanced,
    /// Look again after this long, or when the child changes.
    Hold(Duration),
    Settle,
}

/// How often a child is read while only `backgroundSubagentsRunning` holds
/// its task.
const LIVE_WORK_RECHECK: Duration = Duration::from_secs(1);

/// When the child went quiet, and at which cursor.
pub(super) type Quiet = Option<(Instant, Value)>;

/// Open requests of the head turn; while the task is held, requests with no
/// turn count too.
pub(super) fn pending_requests<'a>(
    snapshot: &'a Value,
    turn_id: &str,
    held: bool,
) -> Vec<&'a Value> {
    snapshot["pendingRequests"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|request| {
            request["turnId"] == turn_id
                || (held && request.get("turnId").is_none_or(Value::is_null))
        })
        .collect()
}

/// A question whose answer reaches the child as a new user message.
pub(super) fn answered_by_message(request: &Value) -> bool {
    request["answerBy"] == "message"
}

impl ChatOrchestrationService {
    /// The head ended while a question waited for its answer by message;
    /// the turn that answer started carries the task on. `Settle` when the
    /// next turn, if any, answers no question of the head.
    pub(super) async fn follow_question_answer(
        &self,
        task: &ChatOrchestrationTask,
        child_chat_id: &str,
        head: &str,
        snapshot: &Value,
    ) -> HoldStep {
        let Some(next) = next_turn_after(snapshot, head) else {
            return HoldStep::Settle;
        };
        let Ok(Some(turn)) = self.runtime.child_turn(child_chat_id, &next, None).await else {
            // Not recorded yet; it may still be the answer.
            return HoldStep::Hold(TASK_POLL);
        };
        if !answers_question_of(&turn, head) {
            return HoldStep::Settle;
        }
        self.advance_head(task, head, &next).await
    }

    /// Moves the task's head from `head` to `next`.
    pub(super) async fn advance_head(
        &self,
        task: &ChatOrchestrationTask,
        head: &str,
        next: &str,
    ) -> HoldStep {
        match self
            .store
            .advance_chat_orchestration_task_turn(&task.task_id, head, next)
            .await
        {
            Ok(Some(task)) => {
                self.emit_change(&task).await;
                HoldStep::Advanced
            }
            _ => HoldStep::Hold(TASK_POLL),
        }
    }

    pub(super) async fn hold_completed_head(
        &self,
        task: &ChatOrchestrationTask,
        child_chat_id: &str,
        head: &str,
        snapshot: &Value,
        quiet: &mut Quiet,
    ) -> HoldStep {
        if let Some(next) = next_turn_after(snapshot, head) {
            *quiet = None;
            let Ok(Some(turn)) = self.runtime.child_turn(child_chat_id, &next, None).await else {
                return HoldStep::Hold(TASK_POLL);
            };
            if !is_continuation(&turn) {
                return HoldStep::Settle;
            }
            return self.advance_head(task, head, &next).await;
        }
        if child_leftover_work(snapshot) {
            *quiet = None;
            let recheck = if recorded_leftover_work(snapshot) {
                self.task_recheck
            } else {
                self.task_recheck.min(LIVE_WORK_RECHECK)
            };
            return HoldStep::Hold(recheck);
        }
        if self.owes_child_wakes(child_chat_id).await {
            *quiet = None;
            return HoldStep::Hold(self.task_recheck);
        }
        let cursor = snapshot.get("cursor").cloned().unwrap_or(Value::Null);
        match quiet {
            Some((since, seen)) if *seen == cursor => {
                let left = SETTLE_QUIET.saturating_sub(since.elapsed());
                if left.is_zero() {
                    HoldStep::Settle
                } else {
                    HoldStep::Hold(left)
                }
            }
            _ => {
                *quiet = Some((Instant::now(), cursor));
                HoldStep::Hold(SETTLE_QUIET)
            }
        }
    }

    /// Whether the child waits on tasks it delegated that will wake it, or
    /// on a wake it is owed; the pump is nudged to deliver such a wake.
    async fn owes_child_wakes(&self, child_chat_id: &str) -> bool {
        if self
            .store
            .list_chat_orchestration_wakes_awaiting_delivery(Some(child_chat_id))
            .await
            .is_ok_and(|wakes| !wakes.is_empty())
        {
            self.wake_pump.owe(child_chat_id);
            return true;
        }
        self.store
            .list_chat_orchestration_tasks(&ChatOrchestrationTaskFilter {
                parent_chat_id: Some(child_chat_id.to_owned()),
                statuses: vec![
                    ChatOrchestrationTaskStatus::Preparing,
                    ChatOrchestrationTaskStatus::Running,
                    ChatOrchestrationTaskStatus::NeedsInput,
                    ChatOrchestrationTaskStatus::CancelRequested,
                ],
                limit: Some(200),
                ..Default::default()
            })
            .await
            .is_ok_and(|page| {
                page.tasks
                    .iter()
                    .any(|task| task.notify != ChatOrchestrationNotify::Never)
            })
    }
}
