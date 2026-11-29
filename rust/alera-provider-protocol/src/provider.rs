use crate::*;
use async_trait::async_trait;

/// A connected runtime. Events are consumed by one owner; callbacks may be driven with `next_event_with`.
#[async_trait]
pub trait Provider: Send {
    fn kind(&self) -> ProviderKind;
    fn capabilities(&self) -> ProviderCapabilities;
    fn reasoning_effort_capabilities(&self) -> ReasoningEffortCapabilities {
        ReasoningEffortCapabilities::default()
    }
    fn native_history_capabilities(&self) -> NativeHistoryCapabilities {
        NativeHistoryCapabilities::default()
    }
    /// What the live session can do with the agent's own sub-agents.
    fn subagent_capabilities(&self) -> SubagentCapabilities {
        SubagentCapabilities::default()
    }
    /// What the live session negotiated to take in a turn, or `None` when
    /// the provider's declared traits already say it.
    fn turn_input_capabilities(&self) -> Option<crate::TurnInputCapabilities> {
        None
    }
    fn session(&self) -> Option<&ProviderSession>;
    /// Where the provider reports the step it is on while a session or turn
    /// starts (see `StartupPhaseReporter`). Set once, before `initialize`.
    fn set_startup_phase_reporter(&mut self, _reporter: StartupPhaseReporter) {}
    async fn initialize(&mut self) -> Result<(), ProviderError>;
    async fn start_session(
        &mut self,
        input: SessionStartInput,
    ) -> Result<ProviderSession, ProviderError>;
    async fn send_turn(&mut self, input: TurnInput) -> Result<TurnStartResult, ProviderError>;
    async fn steer_turn(
        &mut self,
        _input: TurnInput,
        _expected_turn_id: &str,
    ) -> Result<(), ProviderError> {
        Err(ProviderError::Unsupported("native turn steering".into()))
    }
    /// Starts a forked session on a fresh provider connection.
    async fn fork_session(
        &mut self,
        _input: NativeForkInput,
    ) -> Result<NativeForkResult, ProviderError> {
        Err(ProviderError::Unsupported("native session fork".into()))
    }
    async fn rollback_session(
        &mut self,
        _input: NativeRollbackInput,
    ) -> Result<NativeRollbackResult, ProviderError> {
        Err(ProviderError::Unsupported(
            "native conversation rollback".into(),
        ))
    }
    async fn rewind_files(
        &mut self,
        _input: NativeRewindFilesInput,
    ) -> Result<NativeRewindFilesResult, ProviderError> {
        Err(ProviderError::Unsupported(
            "native filesystem rewind".into(),
        ))
    }
    /// Marks (`awaited`) or unmarks background tasks the agent will resume
    /// from, by the task ids the agent saw, and returns the ids it matched.
    /// Ids not running in this session are not returned and change nothing.
    async fn await_background_tasks(
        &mut self,
        _task_ids: &[String],
        _awaited: bool,
    ) -> Result<Vec<String>, ProviderError> {
        Err(ProviderError::Unsupported(
            "awaiting background tasks".into(),
        ))
    }
    /// Uploads the session's native thread and the agent's logs to its vendor
    /// as a bug report. Only an explicit request from the person may call it.
    async fn upload_feedback(
        &mut self,
        _input: FeedbackUploadInput,
    ) -> Result<FeedbackUploadResult, ProviderError> {
        Err(ProviderError::Unsupported("feedback upload".into()))
    }

    /// Names the native session, so the agent's own session list shows the
    /// chat's title. A provider reports a rename it made itself (Claude
    /// `/rename`) as `thread.metadata.updated` with `nativeTitle`.
    async fn rename_session(&mut self, _title: &str) -> Result<(), ProviderError> {
        Err(ProviderError::Unsupported(
            "renaming the native session".into(),
        ))
    }

    /// Starts the agent's own OAuth sign-in for one of its MCP servers, the
    /// one a `runtime.warning` with `mcpSignIn` named, and returns the page
    /// to approve it on. The agent reports how it ended as
    /// `mcp.oauth.completed`. Only an explicit request from the person may
    /// call it.
    async fn start_mcp_sign_in(&mut self, _server: &str) -> Result<McpSignInStart, ProviderError> {
        Err(ProviderError::Unsupported("MCP server sign-in".into()))
    }

    /// Finishes a sign-in [Self::start_mcp_sign_in] started with the address the
    /// browser landed on after approval, which may be a page on this machine
    /// the browser could not load. The agent checks it and runs the OAuth
    /// exchange itself; failures carry a fixed [McpSignInFailure]. Only an
    /// explicit request from the person may call it.
    async fn complete_mcp_sign_in(
        &mut self,
        _server: &str,
        _callback_url: &str,
    ) -> Result<McpSignInFinish, ProviderError> {
        Err(ProviderError::Unsupported("MCP server sign-in".into()))
    }

    /// Stops one provider-native sub-agent by the task id its task events
    /// carry, leaving the session's own turn and other sub-agents running.
    async fn stop_subagent(&mut self, _task_id: &str) -> Result<(), ProviderError> {
        Err(ProviderError::Unsupported("stopping a sub-agent".into()))
    }
    async fn interrupt(&mut self, input: InterruptInput) -> Result<(), ProviderError>;
    async fn respond(&mut self, response: RuntimeResponse) -> Result<(), ProviderError>;
    async fn next_event(&mut self) -> Result<Option<ProviderEvent>, ProviderError>;
    async fn close(&mut self) -> Result<(), ProviderError>;

    async fn next_event_with(
        &mut self,
        handler: &mut dyn RequestHandler,
    ) -> Result<Option<ProviderEvent>, ProviderError> {
        let event = self.next_event().await?;
        if let Some(request) = event
            .as_ref()
            .filter(|event| {
                matches!(
                    &event.kind,
                    EventKind::RequestOpened | EventKind::UserInputRequested
                )
            })
            .and_then(|event| event.runtime_request.as_ref())
        {
            let response = handler.handle(request).await?;
            if response.request_id() != &request.request_id {
                return Err(ProviderError::Validation(
                    "callback response request id does not match".into(),
                ));
            }
            self.respond(response).await?;
        }
        Ok(event)
    }
}

#[async_trait]
pub trait RequestHandler: Send {
    async fn handle(&mut self, request: &RuntimeRequest) -> Result<RuntimeResponse, ProviderError>;
}
