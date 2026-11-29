use alera_agent_transport::{ProcessConfig, DEFAULT_MAX_FRAME_BYTES, DEFAULT_SHUTDOWN_TIMEOUT};
use alera_provider_protocol::{ProviderKind, RuntimeMode};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AcpFlavor {
    #[default]
    Generic,
    Grok,
    Antigravity,
    Registry,
}

#[derive(Debug, Clone)]
pub struct AcpSpawnConfig {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<OsString, OsString>,
    pub max_frame_bytes: usize,
    pub shutdown_timeout: Duration,
}

impl Default for AcpSpawnConfig {
    fn default() -> Self {
        Self {
            executable: PathBuf::from("agent"),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            max_frame_bytes: DEFAULT_MAX_FRAME_BYTES,
            shutdown_timeout: DEFAULT_SHUTDOWN_TIMEOUT,
        }
    }
}

impl From<AcpSpawnConfig> for ProcessConfig {
    fn from(config: AcpSpawnConfig) -> Self {
        Self {
            executable: config.executable,
            args: config.args,
            cwd: config.cwd,
            env: config.env,
            max_frame_bytes: config.max_frame_bytes,
            shutdown_timeout: config.shutdown_timeout,
            ..ProcessConfig::default()
        }
    }
}

#[derive(Debug, Clone)]
pub struct AcpProviderConfig {
    pub provider: ProviderKind,
    pub provider_instance_id: String,
    pub process: ProcessConfig,
    pub client_name: String,
    pub client_version: String,
    pub auth_method: Option<String>,
    pub authenticate_eagerly: bool,
    pub flavor: AcpFlavor,
    pub runtime_mode: RuntimeMode,
    pub request_timeout: Duration,
    pub max_queued_events: usize,
    pub session_mode: Option<String>,
    /// Follow the agent's ACP v2 work state and project its native child
    /// sessions (Claude Agent's `subagent_update` and `session_message`) as
    /// sub-agents. Takes effect only when the agent negotiates ACP v2.
    pub native_child_sessions: bool,
    /// Model ids the user configured for this instance. They are written even
    /// when the session does not list them; the agent validates them.
    pub custom_models: Vec<String>,
    /// The prompt response's `usage` covers exactly that prompt, so it is
    /// the turn's token usage. ACP leaves usage semantics open, so this is
    /// opt-in per agent.
    pub reports_per_turn_prompt_usage: bool,
    /// `clientCapabilities._meta` of `initialize`: agent-specific opt-ins.
    pub client_capabilities_meta: Option<serde_json::Value>,
    /// Writes a new session's model even when its `models` state already
    /// names it: Copilot reports a built-in default there, not the model it
    /// runs (github/copilot-cli#5363, T3 Code `e9e934bb3d`).
    pub always_set_model: bool,
    /// The oldest agent release this flavor runs, and why an older one is
    /// refused (`{version}` names it). Checked at `initialize`, before any
    /// sign-in; an agent that reports no parseable version is let through.
    pub minimum_release: Option<([u64; 3], String)>,
    /// Fails a sent prompt that gets no output for this long while nothing
    /// waits on the person, a tool or a child, and asks the host to replace
    /// the agent (T3 Code `3f905cac2e`). Host sleep does not count.
    pub prompt_inactivity_timeout: Option<Duration>,
}

impl Default for AcpProviderConfig {
    fn default() -> Self {
        Self {
            provider: ProviderKind::Other("acp".into()),
            provider_instance_id: "acp-default".into(),
            process: AcpSpawnConfig::default().into(),
            client_name: "alera".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            auth_method: None,
            authenticate_eagerly: false,
            flavor: AcpFlavor::Generic,
            runtime_mode: RuntimeMode::ApprovalRequired,
            request_timeout: Duration::from_secs(120),
            max_queued_events: 1024,
            session_mode: None,
            native_child_sessions: false,
            custom_models: Vec::new(),
            reports_per_turn_prompt_usage: false,
            client_capabilities_meta: None,
            always_set_model: false,
            minimum_release: None,
            prompt_inactivity_timeout: None,
        }
    }
}

impl AcpProviderConfig {
    pub fn with_process(mut self, process: ProcessConfig) -> Self {
        self.process = process;
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.provider_instance_id.trim().is_empty() {
            return Err("providerInstanceId must not be empty".into());
        }
        if self.client_name.trim().is_empty() {
            return Err("clientName must not be empty".into());
        }
        if self.process.executable.as_os_str().is_empty() {
            return Err("executable must not be empty".into());
        }
        Ok(())
    }
}
