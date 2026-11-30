use crate::{
    AntigravityProviderConfig, ANTIGRAVITY_AUTH_METHOD, ANTIGRAVITY_CLIENT_NAME,
    ANTIGRAVITY_CLIENT_VERSION, MIN_RUNTIME_RELEASE, MISSING_RUNTIME_MESSAGE,
};
use alera_agent_transport::{JsonLineProcess, JsonTransport, ProcessConfig, TransportError};
use alera_provider_acp::{AcpFlavor, AcpProvider, AcpProviderConfig};
use alera_provider_protocol::RuntimeMode;
use alera_provider_protocol::{Provider, ProviderError, ProviderKind};
use async_trait::async_trait;

pub struct AntigravityProvider<T> {
    inner: AcpProvider<T>,
    configured_model: Option<String>,
    goal: crate::goal::NativeGoal,
    events: std::collections::VecDeque<alera_provider_protocol::ProviderEvent>,
    /// Where the runtime keeps this profile's sessions.
    profile_root: Option<std::path::PathBuf>,
    outcome: Option<crate::turn_outcome::OutcomeWatch>,
    /// Sub-agents followed through their own records.
    children: crate::child_work::ChildWork,
}

impl<T: JsonTransport> AntigravityProvider<T> {
    pub fn with_transport(
        transport: T,
        config: AntigravityProviderConfig,
    ) -> Result<Self, ProviderError> {
        config.validate()?;
        let profile_root = crate::session_files::profile_root(&config);
        let children = crate::child_work::ChildWork::new(
            profile_root.clone(),
            ProviderKind::Other("antigravity".into()),
            config.instance_id.clone(),
        );
        Ok(Self {
            children,
            inner: AcpProvider::with_transport(transport, acp_config(&config)),
            configured_model: config.model,
            goal: Default::default(),
            events: Default::default(),
            profile_root,
            outcome: None,
        })
    }

    pub fn inner(&self) -> &AcpProvider<T> {
        &self.inner
    }

    pub fn inner_mut(&mut self) -> &mut AcpProvider<T> {
        &mut self.inner
    }
}

impl AntigravityProvider<JsonLineProcess> {
    pub async fn spawn(config: AntigravityProviderConfig) -> Result<Self, ProviderError> {
        config.validate()?;
        crate::profile_links::link_user_config(&config);
        let process = JsonLineProcess::spawn(process_config(&config))
            .await
            .map_err(spawn_error)?;
        Self::with_transport(process, config)
    }
}

#[async_trait]
impl<T: JsonTransport> Provider for AntigravityProvider<T> {
    fn kind(&self) -> ProviderKind {
        self.inner.kind()
    }

    fn capabilities(&self) -> alera_provider_protocol::ProviderCapabilities {
        self.inner.capabilities()
    }

    /// agy runs its sub-agents as conversations of their own, read from the
    /// profile once a session of a supported runtime (1.5+, checked at the
    /// handshake) runs. They cannot be stopped one by one.
    fn subagent_capabilities(&self) -> alera_provider_protocol::SubagentCapabilities {
        alera_provider_protocol::SubagentCapabilities {
            native_child_sessions: self.children.enabled() && self.inner.session().is_some(),
            stop: false,
        }
    }

    fn turn_input_capabilities(&self) -> Option<alera_provider_protocol::TurnInputCapabilities> {
        self.inner.turn_input_capabilities()
    }

    /// Before a session exists, the wire support: thinking levels are set
    /// through the session's `thought_level` option at start and before a
    /// turn, so the runtime may pass a level the catalog verified. A live
    /// session reports its own levels.
    fn reasoning_effort_capabilities(
        &self,
    ) -> alera_provider_protocol::ReasoningEffortCapabilities {
        if self.inner.session().is_some() {
            return self.inner.reasoning_effort_capabilities();
        }
        alera_provider_protocol::ReasoningEffortCapabilities {
            session: true,
            turn: true,
            model_specific: true,
            values: Vec::new(),
            session_wire_field: Some("session/set_config_option {configId,value}".into()),
            turn_wire_field: Some("session/set_config_option before session/prompt".into()),
        }
    }

    fn session(&self) -> Option<&alera_provider_protocol::ProviderSession> {
        self.inner.session()
    }
    fn set_startup_phase_reporter(
        &mut self,
        reporter: alera_provider_protocol::StartupPhaseReporter,
    ) {
        self.inner.set_startup_phase_reporter(reporter);
    }

    async fn initialize(&mut self) -> Result<(), ProviderError> {
        self.inner.initialize().await
    }

    async fn start_session(
        &mut self,
        mut input: alera_provider_protocol::SessionStartInput,
    ) -> Result<alera_provider_protocol::ProviderSession, ProviderError> {
        if input.model.is_none() {
            input.model = self.configured_model.clone();
        }
        self.inner.start_session(input).await
    }

    async fn send_turn(
        &mut self,
        input: alera_provider_protocol::TurnInput,
    ) -> Result<alera_provider_protocol::TurnStartResult, ProviderError> {
        let objective = self.goal.admit(&input)?;
        let thread_id = input.thread_id.clone();
        let watch = match (&self.profile_root, self.inner.session()) {
            (Some(root), Some(session)) => {
                crate::turn_outcome::watch(root, &session.native_thread_id, "").await
            }
            _ => None,
        };
        let started = self.inner.send_turn(input).await?;
        self.outcome = watch.map(|watch| watch.for_turn(&started.turn_id));
        if let Some(objective) = objective {
            let update = self.goal.started(objective, &started.turn_id);
            self.queue_goal(&thread_id, update);
        }
        Ok(started)
    }

    async fn steer_turn(
        &mut self,
        input: alera_provider_protocol::TurnInput,
        expected_turn_id: &str,
    ) -> Result<(), ProviderError> {
        self.inner.steer_turn(input, expected_turn_id).await
    }

    async fn interrupt(
        &mut self,
        input: alera_provider_protocol::InterruptInput,
    ) -> Result<(), ProviderError> {
        self.inner.interrupt(input).await
    }

    /// Stop with no turn running: `session/cancel` ends agy's detached
    /// children, so a followed one settles as stopped.
    async fn stop_subagent(&mut self, task_id: &str) -> Result<(), ProviderError> {
        let Some(session) = self.inner.session().cloned() else {
            return self.inner.stop_subagent(task_id).await;
        };
        let native = session.native_thread_id.as_str();
        let Some(stopped) = self.children.stop(native, &session.thread_id, task_id) else {
            return self.inner.stop_subagent(task_id).await;
        };
        self.events.extend(stopped);
        self.inner.cancel_session_work().await
    }

    async fn respond(
        &mut self,
        response: alera_provider_protocol::RuntimeResponse,
    ) -> Result<(), ProviderError> {
        self.inner.respond(response).await
    }

    async fn next_event(
        &mut self,
    ) -> Result<Option<alera_provider_protocol::ProviderEvent>, ProviderError> {
        loop {
            if let Some(event) = self.events.pop_front() {
                return Ok(Some(event));
            }
            match self.next_inner_event().await? {
                Next::Event(event) => return Ok(Some(*event)),
                Next::Again => {}
                Next::Ended => return Ok(None),
            }
        }
    }

    async fn close(&mut self) -> Result<(), ProviderError> {
        self.children.clear();
        self.inner.close().await
    }
}

impl<T: JsonTransport> AntigravityProvider<T> {
    /// One event of the inner provider, followed by the sub-agent events it
    /// causes, or the sub-agent reads that came due.
    async fn next_inner_event(&mut self) -> Result<Next, ProviderError> {
        use alera_provider_protocol::EventKind;
        let now = std::time::Instant::now();
        let session = self.inner.session().cloned();
        if let Some(session) = &session {
            if self.children.due(now) {
                let events = self
                    .children
                    .tick(&session.native_thread_id, &session.thread_id, now);
                if !events.is_empty() {
                    self.events.extend(events);
                    return Ok(Next::Again);
                }
            }
        }
        self.inner.set_event_tick(self.children.next_tick(now));
        self.inner
            .set_detached_children_working(self.children.working());
        let Some(mut event) = self.inner.next_event().await? else {
            self.children.clear();
            return Ok(Next::Ended);
        };
        if event.kind == EventKind::Unknown(alera_provider_acp::ACP_TICK_EVENT.into()) {
            return Ok(Next::Again);
        }
        if event.kind == EventKind::TurnCompleted {
            if let Some(watch) = self.outcome.take() {
                if event.turn_id.as_deref() == Some(watch.turn_id()) {
                    watch.settle(&mut event).await;
                } else {
                    self.outcome = Some(watch);
                }
            }
        }
        if let Some(update) = self.goal.observe(&event) {
            let thread_id = event.thread_id.clone();
            self.queue_goal(&thread_id, update);
        }
        let native = session
            .as_ref()
            .map(|session| session.native_thread_id.clone())
            .unwrap_or_default();
        let (keep, follow) = self.children.observe(&event, &native);
        self.events.extend(follow);
        Ok(if keep {
            Next::Event(Box::new(event))
        } else {
            Next::Again
        })
    }

    fn queue_goal(&mut self, thread_id: &str, update: alera_provider_protocol::ProviderGoalUpdate) {
        self.events
            .push_back(alera_provider_protocol::ProviderEvent::new(
                self.inner.kind(),
                self.inner.config().provider_instance_id.clone(),
                thread_id.to_owned(),
                alera_provider_protocol::EventKind::SessionGoalUpdated,
                update.payload(),
                None,
            ));
    }
}

enum Next {
    Event(Box<alera_provider_protocol::ProviderEvent>),
    /// Only queued events, or nothing yet.
    Again,
    Ended,
}

/// A runtime that is not installed reads as the named missing runtime;
/// other spawn failures keep their transport error.
pub fn spawn_error(error: TransportError) -> ProviderError {
    match error {
        TransportError::Spawn { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            ProviderError::Unsupported(MISSING_RUNTIME_MESSAGE.into())
        }
        error => ProviderError::Transport(error),
    }
}

fn acp_config(config: &AntigravityProviderConfig) -> AcpProviderConfig {
    AcpProviderConfig {
        provider: ProviderKind::Other("antigravity".into()),
        provider_instance_id: config.instance_id.clone(),
        process: process_config(config),
        client_name: ANTIGRAVITY_CLIENT_NAME.into(),
        client_version: ANTIGRAVITY_CLIENT_VERSION.into(),
        auth_method: Some(if config.auth_method_id.trim().is_empty() {
            ANTIGRAVITY_AUTH_METHOD.to_owned()
        } else {
            config.auth_method_id.clone()
        }),
        authenticate_eagerly: true,
        flavor: AcpFlavor::Antigravity,
        // SessionStartInput owns the per-session policy. Keep the shared
        // runtime default conservative when it receives ApprovalRequired.
        runtime_mode: RuntimeMode::ApprovalRequired,
        request_timeout: config.request_timeout,
        max_queued_events: 1024,
        session_mode: None,
        native_child_sessions: false,
        custom_models: config.custom_models.clone(),
        reports_per_turn_prompt_usage: false,
        client_capabilities_meta: None,
        always_set_model: false,
        // Refuses the 1.4 `agy_acp_server` before it signs in.
        minimum_release: Some((
            MIN_RUNTIME_RELEASE,
            crate::config::unsupported_runtime_message("{version}"),
        )),
        // agy can leave a prompt open without updates (T3 Code `3f905cac2e`);
        // long tools, children and open requests pause it.
        prompt_inactivity_timeout: Some(crate::PROMPT_INACTIVITY_TIMEOUT),
    }
}

fn process_config(config: &AntigravityProviderConfig) -> ProcessConfig {
    ProcessConfig {
        executable: config.executable.clone(),
        args: config.spawn_args(),
        cwd: config.cwd.clone(),
        env: config.effective_env(),
        max_frame_bytes: config.max_frame_bytes,
        shutdown_timeout: config.shutdown_timeout,
        ..ProcessConfig::default()
    }
}
