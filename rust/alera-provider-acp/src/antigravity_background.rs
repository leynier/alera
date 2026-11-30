//! Antigravity's background commands, after T3 Code `12be92d034`,
//! `f9b9bc742d` and `6edb53026b`. agy ends its prompt while a command it
//! backgrounded still runs, and when the command finishes it replies by
//! itself with no prompt open, ending that reply with a `usage_update`.
//!
//! A command still running when its prompt's turn completes is announced as
//! awaited background work (`task.started`), which keeps the chat working,
//! and ends (`task.completed`) when its tool call does; a daemon never holds
//! the chat. A reply agy starts while no turn runs opens an agent-started
//! turn that its `usage_update` completes. Stop with no turn running sends
//! `session/cancel`, which ends agy's running commands.

use crate::AcpProvider;
use agent_client_protocol::AcpIncoming;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{EventKind, ProviderEvent, SessionStatus};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

/// The origin of a turn agy started after its background work ended.
const BACKGROUND_CONTINUATION_ORIGIN: &str = "backgroundContinuation";
const BACKGROUND_COMMAND_TASK: &str = "background_command";

#[derive(Debug, Default)]
pub(crate) struct AgyBackground {
    /// Command tool calls in progress: id to the command they run.
    running: BTreeMap<String, Option<String>>,
    /// Commands announced as background work.
    held: BTreeMap<String, Option<String>>,
    /// The agent-started turn a wake opened.
    wake_turn: Option<String>,
}

impl AgyBackground {
    pub(crate) fn holds(&self, task_id: &str) -> bool {
        self.held.contains_key(task_id)
    }
}

fn is_reply_start(incoming: &AcpIncoming, root: &str) -> bool {
    match incoming {
        AcpIncoming::Notification { params, .. } => {
            params.get("sessionId").and_then(Value::as_str) == Some(root)
                && matches!(
                    params
                        .pointer("/update/sessionUpdate")
                        .and_then(Value::as_str),
                    Some("agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "plan")
                )
        }
        AcpIncoming::Request(request) => {
            request.method == "session/request_permission"
                && request.params.get("sessionId").and_then(Value::as_str) == Some(root)
        }
        _ => false,
    }
}

fn is_usage_update(kind: &EventKind) -> bool {
    match kind {
        EventKind::ThreadTokenUsageUpdated => true,
        EventKind::Unknown(name) => name == "acp.session-update.usage_update",
        _ => false,
    }
}

/// Announces the commands still running as held background work.
fn hold(
    held: &mut BTreeMap<String, Option<String>>,
    running: BTreeMap<String, Option<String>>,
) -> Vec<(EventKind, String, Option<String>, &'static str)> {
    running
        .into_iter()
        .map(|(id, command)| {
            held.insert(id.clone(), command.clone());
            (EventKind::TaskStarted, id, command, "running")
        })
        .collect()
}

fn command_of(payload: &Value) -> Option<String> {
    let data = &payload["data"];
    data.get("command")
        .and_then(Value::as_str)
        .or_else(|| payload.get("title").and_then(Value::as_str))
        .map(str::to_owned)
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Opens an agent-started turn when agy starts a reply while no turn
    /// runs, and returns its `turn.started`.
    pub(crate) fn antigravity_wake(&mut self, incoming: &AcpIncoming) -> Option<ProviderEvent> {
        if self.config.flavor != crate::AcpFlavor::Antigravity || self.prompt_id.is_some() {
            return None;
        }
        let session = self.session.as_ref()?;
        if session.active_turn_id.is_some() || !is_reply_start(incoming, &session.native_thread_id)
        {
            return None;
        }
        let turn_id = format!("turn:{}", Uuid::new_v4());
        let mut event = ProviderEvent::new(
            self.config.provider.clone(),
            self.config.provider_instance_id.clone(),
            session.thread_id.clone(),
            EventKind::TurnStarted,
            json!({
                "model": session.model,
                "agentStarted": {"origin": BACKGROUND_CONTINUATION_ORIGIN},
            }),
            None,
        );
        event.turn_id = Some(turn_id.clone());
        if let Some(active) = self.session.as_mut() {
            active.status = SessionStatus::Running;
            active.active_turn_id = Some(turn_id.clone());
        }
        self.agy_background.wake_turn = Some(turn_id);
        Some(event)
    }

    /// Follows command tool calls, and returns the events that announce or
    /// end background work and close a wake turn, to follow `event`.
    pub(crate) fn settle_antigravity_background(
        &mut self,
        event: &ProviderEvent,
    ) -> Vec<ProviderEvent> {
        if self.config.flavor != crate::AcpFlavor::Antigravity {
            return Vec::new();
        }
        let command_item =
            event.payload.get("itemType").and_then(Value::as_str) == Some("command_execution");
        let state = &mut self.agy_background;
        // (kind, task id, command, status) of the task events to follow.
        let mut tasks: Vec<(EventKind, String, Option<String>, &str)> = Vec::new();
        let mut wake_done = None;
        match &event.kind {
            EventKind::ItemStarted | EventKind::ItemUpdated if command_item => {
                let daemon =
                    event.payload.pointer("/data/rawInput/IsDaemon") == Some(&Value::Bool(true));
                if let (Some(id), false) = (event.item_id.clone(), daemon) {
                    state.running.insert(id, command_of(&event.payload));
                }
            }
            EventKind::ItemCompleted => {
                if let Some(id) = event.item_id.as_deref() {
                    state.running.remove(id);
                    if let Some(command) = state.held.remove(id) {
                        let failed =
                            event.payload.get("status").and_then(Value::as_str) == Some("failed");
                        let status = if failed { "failed" } else { "completed" };
                        tasks.push((EventKind::TaskCompleted, id.to_owned(), command, status));
                    }
                }
            }
            // A stopped or failed turn's commands end with it.
            EventKind::TurnCompleted => {
                let running = std::mem::take(&mut state.running);
                if event.payload.get("state").and_then(Value::as_str) == Some("completed") {
                    tasks.extend(hold(&mut state.held, running));
                }
            }
            // The usage that closes a reply agy started on its own.
            EventKind::ThreadTokenUsageUpdated | EventKind::Unknown(_)
                if is_usage_update(&event.kind) =>
            {
                if let Some(turn_id) = state.wake_turn.take() {
                    let running = std::mem::take(&mut state.running);
                    tasks.extend(hold(&mut state.held, running));
                    wake_done = Some(turn_id);
                }
            }
            _ => {}
        }
        let mut follow: Vec<ProviderEvent> = crate::antigravity_subagents::subagent_task(event)
            .into_iter()
            .collect();
        if let Some(turn_id) = wake_done {
            follow.push(self.wake_completed(&turn_id));
        }
        for (kind, id, command, status) in tasks {
            follow.push(self.task_event(kind, &id, command, status));
        }
        follow
    }

    /// Sends `session/cancel` for the session with no turn running: agy
    /// ends its running commands and the children it runs detached.
    pub async fn cancel_session_work(
        &mut self,
    ) -> Result<(), alera_provider_protocol::ProviderError> {
        let session = self
            .session
            .clone()
            .ok_or(alera_provider_protocol::ProviderError::Closed)?;
        self.client
            .cancel(&session.native_thread_id)
            .await
            .map_err(crate::runtime_response::acp_error)
    }

    fn task_event(
        &self,
        kind: EventKind,
        task_id: &str,
        command: Option<String>,
        status: &str,
    ) -> ProviderEvent {
        let mut payload = json!({
            "taskId": task_id,
            "taskType": BACKGROUND_COMMAND_TASK,
            "description": command,
            "status": status,
        });
        if kind == EventKind::TaskStarted {
            payload["awaited"] = Value::Bool(true);
        }
        let thread = self
            .session
            .as_ref()
            .map(|session| session.thread_id.clone())
            .unwrap_or_default();
        ProviderEvent::new(
            self.config.provider.clone(),
            self.config.provider_instance_id.clone(),
            thread,
            kind,
            payload,
            None,
        )
    }

    fn wake_completed(&mut self, turn_id: &str) -> ProviderEvent {
        if let Some(active) = self.session.as_mut() {
            if active.active_turn_id.as_deref() == Some(turn_id) {
                active.active_turn_id = None;
                active.status = SessionStatus::Ready;
            }
        }
        let thread = self
            .session
            .as_ref()
            .map(|session| session.thread_id.clone())
            .unwrap_or_default();
        let mut event = ProviderEvent::new(
            self.config.provider.clone(),
            self.config.provider_instance_id.clone(),
            thread,
            EventKind::TurnCompleted,
            json!({"state": "completed", "stopReason": "end_turn"}),
            None,
        );
        event.turn_id = Some(turn_id.to_owned());
        event
    }
}
