#[path = "attachments.rs"]
mod attachments;
#[path = "background_wait.rs"]
mod background_wait;
#[path = "callbacks.rs"]
mod callbacks;
#[path = "canonical_payload.rs"]
mod canonical_payload;
#[path = "command_output.rs"]
mod command_output;
#[path = "compaction.rs"]
mod compaction;
#[path = "context_usage.rs"]
mod context_usage;
#[path = "elicitation.rs"]
mod elicitation;
#[path = "failure.rs"]
mod failure;
#[path = "history.rs"]
mod history;
#[path = "lifecycle.rs"]
mod lifecycle;
#[path = "lineage.rs"]
mod lineage;
#[path = "mapping.rs"]
mod mapping;
#[path = "mapping_stream.rs"]
mod mapping_stream;
#[path = "mcp.rs"]
mod mcp;
#[path = "mcp_sign_in.rs"]
mod mcp_sign_in;
#[path = "permission_mode.rs"]
mod permission_mode;
#[path = "progress_text.rs"]
mod progress_text;
#[path = "reasoning_effort.rs"]
mod reasoning_effort;
#[path = "request_events.rs"]
mod request_events;
#[path = "runtime_response.rs"]
mod runtime_response;
#[path = "session_title.rs"]
mod session_title;
#[path = "slash_commands.rs"]
mod slash_commands;
#[path = "startup.rs"]
mod startup;
#[path = "startup_phase.rs"]
mod startup_phase;
#[path = "subagent_result.rs"]
mod subagent_result;
#[path = "system_notices.rs"]
mod system_notices;
#[path = "task_list.rs"]
mod task_list;
#[path = "turn_signals.rs"]
mod turn_signals;
#[path = "turns.rs"]
mod turns;
#[path = "user_messages.rs"]
mod user_messages;
#[path = "workflow.rs"]
mod workflow;

use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{
    ApprovalPolicy, EventKind, InteractionMode, InterruptInput, Provider, ProviderCapabilities,
    ProviderError, ProviderEvent, ProviderKind, ProviderSession, RawEvent, RequestKind,
    RuntimeMode, RuntimeRequest, RuntimeResponse, SandboxMode, SessionStartInput, SessionStatus,
    StreamKind, TurnInput, TurnStartResult,
};
use async_trait::async_trait;
use callbacks::{install_callbacks, PendingResponse, RequestNotice};
use claude_agent_sdk::{ClaudeAgentOptions, ClaudeClient, ClaudeSdkError};
use failure::sdk_error;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex};

const EMPTY_SESSION_NOTICE: &str =
    "The earlier Claude session never saved a message, so a new session continues this chat.";
const MESSAGE_SOURCE: &str = "claude.sdk.message";
const PERMISSION_SOURCE: &str = "claude.sdk.permission";
// SDK MCP control frames share the SDK message source.
const MCP_SOURCE: &str = MESSAGE_SOURCE;

/// Configuration shared by process-backed and injected-transport providers.
#[derive(Clone)]
pub struct ClaudeProviderConfig {
    pub provider_instance_id: String,
    pub options: ClaudeAgentOptions,
}

impl Default for ClaudeProviderConfig {
    fn default() -> Self {
        Self {
            provider_instance_id: "claude".into(),
            options: ClaudeAgentOptions::default(),
        }
    }
}

/// A provider adapter backed by Claude Code's stream-json SDK.
pub struct ClaudeProvider {
    config: ClaudeProviderConfig,
    transport: Option<Box<dyn JsonTransport>>,
    client: Option<ClaudeClient>,
    initialized: bool,
    closed: bool,
    session: Option<ProviderSession>,
    active_turn_id: Arc<Mutex<Option<String>>>,
    thread_id: Arc<Mutex<Option<String>>>,
    request_tx: mpsc::Sender<RequestNotice>,
    request_rx: mpsc::Receiver<RequestNotice>,
    pending: Arc<Mutex<HashMap<String, PendingResponse>>>,
    next_request: Arc<AtomicU64>,
    next_turn: u64,
    queued_events: VecDeque<ProviderEvent>,
    streamed_text_message_ids: std::collections::HashSet<String>,
    streamed_thinking_message_ids: std::collections::HashSet<String>,
    streamed_text_unscoped: bool,
    streamed_thinking_unscoped: bool,
    stream_message_id: Option<String>,
    open_items: HashMap<String, String>,
    stream_items: HashMap<String, String>,
    session_effort: Option<String>,
    // Launch permission mode, its Full Access step-down and the mode plan turns return to.
    permission: permission_mode::LaunchPermission,
    plan_interaction: Arc<AtomicBool>,
    file_checkpointing: bool,
    fork_source_native_thread_id: Option<String>,
    pending_user_prompt: Option<user_messages::UserPromptCorrelation>,
    turn_failure: failure::TurnFailureEvidence,
    // `initialize` described the commands, so `system/init` names are ignored.
    described_commands: bool,
    background_tasks: background_wait::BackgroundTasks,
    workflow_tasks: workflow::WorkflowTasks,
    turn_signals: turn_signals::TurnSignals,
    task_tools: task_list::TaskTools,
    command_output: command_output::tail::CommandOutputTails,
    // What the conversation retains of the image and PDF budget.
    attachment_budget: attachments::AttachmentBudget,
    context_usage: context_usage::ContextUsage,
    startup_phase: startup_phase::ClaudeStartupPhase,
    // The title a `session_title_changed` frame reported, until `/rename` ends.
    native_title: Option<String>,
    mcp_sign_ins: mcp_sign_in::McpSignIns,
}

#[async_trait]
impl Provider for ClaudeProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities {
            mcp_injection: alera_provider_protocol::McpInjectionCapabilities {
                stdio: true,
                http: true,
            },
            resume: true,
            interrupt: true,
            approvals: true,
            user_input: true,
            mcp_elicitation: true,
            streaming: true,
            native_turn_ids: false,
            multiple_threads: false,
            model_switch: false,
            steer: false,
            snapshot: false,
            rollback: false,
            fork: true,
        }
    }

    fn session(&self) -> Option<&ProviderSession> {
        self.session.as_ref()
    }

    fn reasoning_effort_capabilities(
        &self,
    ) -> alera_provider_protocol::ReasoningEffortCapabilities {
        reasoning_effort::capabilities()
    }

    fn native_history_capabilities(&self) -> alera_provider_protocol::NativeHistoryCapabilities {
        alera_provider_protocol::NativeHistoryCapabilities {
            file_checkpointing: true,
            fork_at_message: true,
            rewind_files: self.file_checkpointing && self.session.is_some() && !self.closed,
            ..Default::default()
        }
    }

    async fn fork_session(
        &mut self,
        input: alera_provider_protocol::NativeForkInput,
    ) -> Result<alera_provider_protocol::NativeForkResult, ProviderError> {
        self.fork_native(input).await
    }

    async fn rewind_files(
        &mut self,
        input: alera_provider_protocol::NativeRewindFilesInput,
    ) -> Result<alera_provider_protocol::NativeRewindFilesResult, ProviderError> {
        self.rewind_native_files(input).await
    }

    fn set_startup_phase_reporter(
        &mut self,
        reporter: alera_provider_protocol::StartupPhaseReporter,
    ) {
        self.startup_phase.set_reporter(reporter);
    }

    async fn initialize(&mut self) -> Result<(), ProviderError> {
        if self.closed {
            return Err(ProviderError::Closed);
        }
        self.initialized = true;
        Ok(())
    }

    async fn start_session(
        &mut self,
        input: SessionStartInput,
    ) -> Result<ProviderSession, ProviderError> {
        input.validate()?;
        if !self.initialized {
            return Err(ProviderError::InvalidState(
                "initialize must be called before start_session".into(),
            ));
        }
        if self.session.is_some() {
            return Err(ProviderError::InvalidState(
                "Claude provider supports one session at a time".into(),
            ));
        }
        let (mut options, stepped_down) = self.launch_options(&input)?;
        // A session that never saved a message cannot be resumed, so a fresh
        // one continues the chat; its id binds at init.
        let replaced = self.fork_source_native_thread_id.is_none()
            && options.resume.as_deref().is_some_and(|id| {
                crate::claude_session_has_no_conversation(&options.env, options.cwd.as_deref(), id)
            });
        if replaced {
            options.resume = None;
        }
        // A resumed or forked conversation may already hold documents.
        self.attachment_budget = if options.resume.is_some() {
            attachments::AttachmentBudget::inherited()
        } else {
            Default::default()
        };
        self.session_effort = options.effort.clone();
        // The session's cwd, model and `--settings` pick the compaction window.
        self.context_usage = context_usage::ContextUsage::new(
            crate::context_settings::auto_compact_window(&options),
        );
        let plan_at_start = options.permission_mode.as_deref() == Some("plan")
            && input.options.get("interactionMode").and_then(Value::as_str) == Some("plan");
        self.plan_interaction.store(plan_at_start, Ordering::SeqCst);
        self.permission =
            permission_mode::LaunchPermission::new(&options, plan_at_start, stepped_down);
        self.file_checkpointing = options.enable_file_checkpointing;
        self.command_output = command_output::tail::CommandOutputTails::new(
            command_output::tail::task_output_root(&options.env),
        );
        *self.thread_id.lock().await = Some(input.thread_id.clone());
        // The CLI loads the conversation it resumes before it answers.
        self.startup_phase.resuming(options.resume.is_some());
        let client = self.connect_client(options).await;
        self.startup_phase.resuming(false);
        let client = client?;
        self.client = Some(client);
        let native_thread_id = if self.fork_source_native_thread_id.is_some() || replaced {
            format!("pending:{}", input.thread_id)
        } else {
            input
                .resume_thread_id
                .clone()
                .unwrap_or_else(|| format!("pending:{}", input.thread_id))
        };
        let session = ProviderSession {
            provider: ProviderKind::Claude,
            provider_instance_id: self.config.provider_instance_id.clone(),
            thread_id: input.thread_id,
            native_thread_id,
            status: SessionStatus::Ready,
            model: input.model.or_else(|| self.config.options.model.clone()),
            cwd: input.cwd.or_else(|| self.config.options.cwd.clone()),
            active_turn_id: None,
        };
        self.session = Some(session.clone());
        self.queue_session_events();
        if replaced {
            let notice = json!({ "message": EMPTY_SESSION_NOTICE });
            self.queue(self.event(
                EventKind::RuntimeWarning,
                notice.clone(),
                self.raw("session", notice),
            ));
        }
        self.queue_initialize_commands();
        Ok(session)
    }

    async fn send_turn(&mut self, input: TurnInput) -> Result<TurnStartResult, ProviderError> {
        self.send_native_turn(input).await
    }

    async fn rename_session(&mut self, title: &str) -> Result<(), ProviderError> {
        self.rename_native_session(title).await
    }

    async fn await_background_tasks(
        &mut self,
        task_ids: &[String],
        _awaited: bool,
    ) -> Result<Vec<String>, ProviderError> {
        if self.session.is_none() || self.closed {
            return Err(ProviderError::InvalidState(
                "session has not started".into(),
            ));
        }
        // The runtime holds the marks; Claude itself never needs them.
        Ok(self.background_tasks.matching(task_ids))
    }

    async fn stop_subagent(&mut self, task_id: &str) -> Result<(), ProviderError> {
        if self.session.is_none() || self.closed {
            return Err(ProviderError::InvalidState(
                "session has not started".into(),
            ));
        }
        if !self.background_tasks.running_subagent(task_id) {
            return Err(ProviderError::InvalidState(
                "the sub-agent is not running".into(),
            ));
        }
        self.client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?
            .stop_task(task_id)
            .await
            .map_err(sdk_error)
    }

    async fn start_mcp_sign_in(
        &mut self,
        server: &str,
    ) -> Result<alera_provider_protocol::McpSignInStart, ProviderError> {
        self.start_native_mcp_sign_in(server).await
    }

    async fn complete_mcp_sign_in(
        &mut self,
        server: &str,
        callback_url: &str,
    ) -> Result<alera_provider_protocol::McpSignInFinish, ProviderError> {
        self.complete_native_mcp_sign_in(server, callback_url).await
    }

    async fn interrupt(&mut self, input: InterruptInput) -> Result<(), ProviderError> {
        let session = self
            .session
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session has not started".into()))?;
        if input.thread_id != session.thread_id {
            return Err(ProviderError::Validation(
                "interrupt threadId does not match session".into(),
            ));
        }
        let active = self.active_turn_id.lock().await.clone();
        if let Some(turn_id) = &input.turn_id {
            if active.as_deref() != Some(turn_id.as_str()) {
                return Err(ProviderError::Validation(
                    "interrupt turnId does not match active turn".into(),
                ));
            }
        }
        if active.is_none() {
            return Err(ProviderError::InvalidState(
                "no active turn to interrupt".into(),
            ));
        }
        self.client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?
            .interrupt()
            .await
            .map_err(sdk_error)
    }

    async fn respond(&mut self, response: RuntimeResponse) -> Result<(), ProviderError> {
        self.respond_runtime(response).await
    }

    async fn next_event(&mut self) -> Result<Option<ProviderEvent>, ProviderError> {
        self.queue_withdrawn_requests().await;
        loop {
            if let Some(event) = self.pop_validated()? {
                return Ok(Some(event));
            }
            if self.closed {
                return Ok(None);
            }
            let message = {
                let client = self
                    .client
                    .as_ref()
                    .ok_or_else(|| ProviderError::InvalidState("session has not started".into()))?;
                let message_future = client.next_message();
                let poll_at = tokio::time::Instant::from_std(self.command_output.next_poll());
                let tailing = self.command_output.is_active();
                let sign_in_at = self.mcp_sign_ins.next_poll();
                let signing_in = self.mcp_sign_ins.is_active();
                tokio::select! {
                    notice = self.request_rx.recv() => {
                        let Some(notice) = notice else {
                            return Ok(None);
                        };
                        match self.request_opened_event(notice).await? {
                            Some(event) => return Ok(Some(event)),
                            None => continue,
                        }
                    }
                    result = message_future => result.map_err(sdk_error)?,
                    _ = tokio::time::sleep_until(poll_at), if tailing => {
                        let output = self.poll_command_output();
                        self.queued_events.extend(output);
                        continue;
                    }
                    _ = tokio::time::sleep_until(sign_in_at), if signing_in => {
                        let events = self.poll_mcp_sign_ins().await;
                        self.queued_events.extend(events);
                        continue;
                    }
                }
            };
            if let Some(message) = message {
                let events = self.map_message(message);
                self.queued_events.extend(events);
            } else {
                return Ok(None);
            }
        }
    }

    async fn close(&mut self) -> Result<(), ProviderError> {
        if self.closed {
            return Ok(());
        }
        self.pending.lock().await.clear();
        self.command_output.clear();
        self.pending_user_prompt = None;
        self.background_tasks.clear();
        if let Some(client) = &self.client {
            client.close().await.map_err(sdk_error)?;
        } else if let Some(mut transport) = self.transport.take() {
            transport.close().await.map_err(ProviderError::Transport)?;
        }
        if self.session.is_some() {
            self.queue(self.event(
                EventKind::SessionExited,
                json!({
                    "reason": "provider closed",
                    "recoverable": false,
                    "exitKind": "graceful"
                }),
                self.raw("session", json!({ "status": "stopped" })),
            ));
            if let Some(session) = &mut self.session {
                session.status = SessionStatus::Stopped;
                session.active_turn_id = None;
            }
        }
        self.closed = true;
        Ok(())
    }
}
