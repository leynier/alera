use std::time::Duration;

use crate::terminal_host::host_error::HostError;
use alera_core::runtime::ChatOrchestrationTaskStatus;
use serde_json::json;

use super::continuation::{chain_start, chain_turns, moved_head};
use super::monitor_hold::{answered_by_message, pending_requests, HoldStep};
use super::monitor_wakes::{MonitorGuard, TASK_POLL};
use super::question_wakes::Questions;
use super::service::ChatOrchestrationService;
use super::tasks::{final_assistant_text, matching_turn, parse_turn_status, transition_status};
use super::wakes::deliver_next_wake;

impl ChatOrchestrationService {
    pub(crate) fn resume_task_monitors(
        &self,
        tasks: &[alera_core::runtime::ChatOrchestrationTask],
    ) {
        for task in tasks.iter().filter(|task| !task.status.is_terminal()) {
            if let Some(child) = &task.child_chat_id {
                self.spawn_task_monitor(
                    task.task_id.clone(),
                    child.clone(),
                    format!("chat-orchestration-task:{}", task.task_id),
                );
            }
        }
    }

    pub(super) async fn fail_task(
        &self,
        task_id: &str,
        child_chat_id: Option<String>,
        error_code: &str,
        error: String,
    ) {
        let Ok(Some(task)) = self.store.chat_orchestration_task(task_id).await else {
            return;
        };
        if task.status.is_terminal() {
            return;
        }
        let (from, to, code) = if task.status == ChatOrchestrationTaskStatus::CancelRequested {
            (task.status, ChatOrchestrationTaskStatus::Cancelled, None)
        } else {
            (
                task.status,
                ChatOrchestrationTaskStatus::Failed,
                Some(error_code.to_owned()),
            )
        };
        let error = match to {
            ChatOrchestrationTaskStatus::Failed => self
                .with_model_refusal_hint(&task, Some(error.clone()))
                .await
                .unwrap_or(error),
            _ => error,
        };
        let transition = transition_status(
            from,
            to,
            child_chat_id.or(task.child_chat_id),
            task.child_turn_id,
            None,
            code,
            Some(error),
        );
        if let Ok(alera_core::runtime::ChatOrchestrationTransitionOutcome::Applied {
            task, ..
        }) = self
            .store
            .transition_chat_orchestration_task(task_id, &transition)
            .await
        {
            self.emit_change(&task).await;
            self.deliver_task_wake(&task).await;
        }
    }

    /// Follows `task_id` until it settles, unless a monitor already does.
    pub(super) fn spawn_task_monitor(
        &self,
        task_id: String,
        child_chat_id: String,
        client_message_id: String,
    ) {
        let Some(guard) = self.monitors.claim(&task_id, &child_chat_id) else {
            return;
        };
        if let Some(events) = self.monitors.start_listener(|| self.runtime.subscribe()) {
            let monitors = self.monitors.clone();
            let _ = self
                .jobs
                .spawn(async move { monitors.listen(events).await });
        }
        let service = self.clone();
        let _ = self.jobs.spawn(async move {
            service
                .monitor_task(guard, task_id, child_chat_id, client_message_id)
                .await;
        });
    }

    async fn monitor_task(
        &self,
        guard: MonitorGuard,
        task_id: String,
        child_chat_id: String,
        client_message_id: String,
    ) {
        self.follow_task(&guard, &task_id, child_chat_id, client_message_id)
            .await;
        if !self.jobs.is_closed() {
            self.withdraw_task_questions(&task_id).await;
        }
    }

    async fn follow_task(
        &self,
        monitor: &MonitorGuard,
        task_id: &str,
        child_chat_id: String,
        client_message_id: String,
    ) {
        let task_id = task_id.to_owned();
        let mut quiet = None;
        let mut questions = Questions::default();
        let mut outdated = false;
        loop {
            let mut task = match self.store.chat_orchestration_task(&task_id).await {
                Ok(Some(task)) => task,
                _ => return,
            };
            if task.status.is_terminal() {
                return;
            }
            if task.status == ChatOrchestrationTaskStatus::CancelRequested {
                match self.stop_task_input(&task).await {
                    Ok(false) => {
                        if self.settle_task_cancelled(&task).await.is_ok() {
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    Ok(true) => {}
                    Err(error) => {
                        let missing = matches!(&error, HostError::Conflict {code, ..} if code == "chat_not_found" || code == "chatNotFound");
                        if missing {
                            self.fail_task(
                                &task_id,
                                Some(child_chat_id.clone()),
                                "childUnavailable",
                                error.wire_message(),
                            )
                            .await;
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                }
            }
            let remote = task.host_id.as_deref().is_some_and(|host| host != "local");
            monitor.begin_read(remote);
            let snapshot = match self.runtime.snapshot(&child_chat_id).await {
                Ok(snapshot) => snapshot,
                Err(error) => {
                    let missing = matches!(&error, HostError::Conflict {code, ..} if code == "chat_not_found" || code == "chatNotFound");
                    if remote && !missing {
                        tokio::time::sleep(Duration::from_secs(1)).await;
                        continue;
                    }
                    self.fail_task(
                        &task_id,
                        Some(child_chat_id.clone()),
                        "childUnavailable",
                        error.wire_message(),
                    )
                    .await;
                    return;
                }
            };
            // A task that moved along continuation turns, and a follow-up,
            // follow their stored head; otherwise the brief's message names
            // the turn.
            let turn_id = match moved_head(&task) {
                Some(head) => Some(head.to_owned()),
                None => self
                    .runtime
                    .turn_for_client_message(&child_chat_id, &client_message_id)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|turn| turn["turnId"].as_str().map(ToOwned::to_owned))
                    .or_else(|| matching_turn(&snapshot, &client_message_id).map(|(_, turn)| turn))
                    .or_else(|| task.child_turn_id.clone()),
            };
            let Some(turn_id) = turn_id else {
                monitor.wait(self.task_recheck, false).await;
                continue;
            };
            if task.child_turn_id.as_deref() != Some(turn_id.as_str()) {
                task = match self
                    .store
                    .record_chat_orchestration_task_turn(&task_id, &child_chat_id, &turn_id)
                    .await
                {
                    Ok(task) => task,
                    Err(error) => {
                        self.fail_task(
                            &task_id,
                            Some(child_chat_id.clone()),
                            "turn_link_conflict",
                            error.to_string(),
                        )
                        .await;
                        return;
                    }
                };
                self.emit_change(&task).await;
                if task.status.is_terminal() {
                    return;
                }
            }
            let durable_turn = self
                .runtime
                .child_turn(&child_chat_id, &turn_id, chain_start(&task))
                .await
                .ok()
                .flatten();
            let status = durable_turn
                .as_ref()
                .and_then(|turn| turn.turn_status.clone())
                .or_else(|| parse_turn_status(&snapshot, &turn_id));
            // The turn ended after the snapshot was read: its error is only
            // in a newer one, read once more.
            let ended_since = status.as_deref() != Some("running")
                && parse_turn_status(&snapshot, &turn_id).as_deref() == Some("running");
            if ended_since && !std::mem::replace(&mut outdated, true) {
                continue;
            }
            // A completed head may still be held for the child's leftover
            // work; requests without a turn then belong to the task too.
            let holdable = status.as_deref() == Some("completed")
                && task.status != ChatOrchestrationTaskStatus::CancelRequested;
            let requests = pending_requests(&snapshot, &turn_id, holdable);
            // A question answered by message outlives its turn (the runtime
            // restarted while it waited): the task waits for the answer.
            let awaits_answer = task.status != ChatOrchestrationTaskStatus::CancelRequested
                && requests.iter().any(|request| answered_by_message(request));
            let open = status.as_deref() == Some("running") || holdable || awaits_answer;
            let pending = requests.len();
            if task.status == ChatOrchestrationTaskStatus::NeedsInput
                || (pending > 0 && open && task.status == ChatOrchestrationTaskStatus::Running)
            {
                self.set_input_owner(&task, &requests).await;
            }
            self.route_questions(&task, &child_chat_id, &requests, &mut questions)
                .await;
            if pending > 0 && open && task.status == ChatOrchestrationTaskStatus::Running {
                self.move_task(
                    &task_id,
                    &child_chat_id,
                    &turn_id,
                    task.status,
                    ChatOrchestrationTaskStatus::NeedsInput,
                )
                .await;
                monitor.wait(TASK_POLL, false).await;
                continue;
            }
            let mut pause = questions.pause(self.task_recheck);
            if pending == 0 && open && task.status == ChatOrchestrationTaskStatus::NeedsInput {
                let moved = self
                    .move_task(
                        &task_id,
                        &child_chat_id,
                        &turn_id,
                        task.status,
                        ChatOrchestrationTaskStatus::Running,
                    )
                    .await;
                if !moved {
                    pause = TASK_POLL;
                }
            }
            if holdable {
                if pending > 0 {
                    monitor.wait(pause, false).await;
                    continue;
                }
                match self
                    .hold_completed_head(&task, &child_chat_id, &turn_id, &snapshot, &mut quiet)
                    .await
                {
                    HoldStep::Advanced => continue,
                    HoldStep::Hold(again) => {
                        // A change of any kind restarts the quiet.
                        monitor.wait(pause.min(again), quiet.is_some()).await;
                        continue;
                    }
                    HoldStep::Settle => {}
                }
            }
            if awaits_answer {
                monitor.wait(pause, false).await;
                continue;
            }
            if !holdable && status.as_deref().is_some_and(|status| status != "running") {
                match self
                    .follow_question_answer(&task, &child_chat_id, &turn_id, &snapshot)
                    .await
                {
                    HoldStep::Advanced => continue,
                    HoldStep::Hold(again) => {
                        monitor.wait(pause.min(again), false).await;
                        continue;
                    }
                    HoldStep::Settle => {}
                }
            }
            let Some(status) = status else {
                monitor.wait(pause, false).await;
                continue;
            };
            let Some(mut next) = (match status.as_str() {
                "completed" => Some(ChatOrchestrationTaskStatus::Completed),
                "failed" => Some(ChatOrchestrationTaskStatus::Failed),
                "interrupted" => Some(ChatOrchestrationTaskStatus::Interrupted),
                "cancelled" => Some(ChatOrchestrationTaskStatus::Cancelled),
                _ => None,
            }) else {
                monitor.wait(pause, false).await;
                continue;
            };
            if task.status == ChatOrchestrationTaskStatus::CancelRequested
                && next == ChatOrchestrationTaskStatus::Interrupted
            {
                next = ChatOrchestrationTaskStatus::Cancelled;
            }
            let result_text = durable_turn
                .as_ref()
                .and_then(|turn| turn.final_assistant_text.clone())
                .or_else(|| {
                    chain_turns(&snapshot, chain_start(&task), &turn_id)
                        .iter()
                        .rev()
                        .find_map(|turn| final_assistant_text(&snapshot, turn))
                });
            let error_message = snapshot["turns"]
                .as_array()
                .and_then(|turns| turns.iter().find(|turn| turn["turnId"] == turn_id))
                .and_then(|turn| turn["errorMessage"].as_str())
                .map(ToOwned::to_owned);
            let error_message = match next {
                ChatOrchestrationTaskStatus::Failed => {
                    self.with_model_refusal_hint(&task, error_message).await
                }
                _ => error_message,
            };
            let transition = transition_status(
                task.status,
                next,
                Some(child_chat_id.clone()),
                Some(turn_id.clone()),
                result_text,
                (next == ChatOrchestrationTaskStatus::Failed).then_some("turnFailed".into()),
                error_message,
            );
            match self
                .store
                .transition_chat_orchestration_task(&task_id, &transition)
                .await
            {
                Ok(alera_core::runtime::ChatOrchestrationTransitionOutcome::Applied {
                    task,
                    ..
                }) => {
                    self.emit_change(&task).await;
                    self.deliver_task_wake(&task).await;
                    return;
                }
                Ok(alera_core::runtime::ChatOrchestrationTransitionOutcome::Rejected {
                    current,
                }) if current.status.is_terminal() => return,
                _ => {}
            }
            monitor.wait(TASK_POLL, false).await;
        }
    }

    /// Whether the task moved from `from` to `to`.
    async fn move_task(
        &self,
        task_id: &str,
        child_chat_id: &str,
        turn_id: &str,
        from: ChatOrchestrationTaskStatus,
        to: ChatOrchestrationTaskStatus,
    ) -> bool {
        let transition = transition_status(
            from,
            to,
            Some(child_chat_id.to_owned()),
            Some(turn_id.to_owned()),
            None,
            None,
            None,
        );
        if let Ok(alera_core::runtime::ChatOrchestrationTransitionOutcome::Applied {
            task, ..
        }) = self
            .store
            .transition_chat_orchestration_task(task_id, &transition)
            .await
        {
            self.emit_change(&task).await;
            return true;
        }
        false
    }

    pub(super) async fn deliver_task_wake(
        &self,
        task: &alera_core::runtime::ChatOrchestrationTask,
    ) {
        if self.jobs.is_closed() {
            return;
        }
        if let Some(parent) = &task.parent_chat_id {
            // A busy or unreachable parent is owed the wake; the pump
            // delivers it once the parent goes idle.
            if !matches!(
                deliver_next_wake(&self.store, self.runtime.as_ref(), parent, &self.events).await,
                Ok(true)
            ) {
                self.wake_pump.owe(parent);
            }
        }
    }

    pub(super) async fn emit_change(&self, task: &alera_core::runtime::ChatOrchestrationTask) {
        self.events
            .changed(json!({
                "taskId": task.task_id,
                "parentChatId": task.parent_chat_id,
                "childChatId": task.child_chat_id,
                "workspaceId": task.workspace_id,
            }))
            .await;
    }
}
