use alera_provider_protocol::{ProviderError, RuntimeMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

pub const ANTIGRAVITY_AUTH_METHOD: &str = "oauth-personal";
pub const GEMINI_HOME_ENV: &str = "GEMINI_HOME";
pub const FORCE_FILE_STORAGE_ENV: &str = "AGY_ACP_FORCE_FILE_STORAGE";
/// Where `agy acp` keeps its sessions beneath the profile, the folder the 1.4
/// server used, so probes and transcripts read the same place.
pub const APP_DATA_DIR: &str = "antigravity-acp";
/// Why an Antigravity chat cannot start when its runtime is missing. It names
/// no path, and keeps "not found" so the runtime still reads it as a missing
/// provider.
pub const MISSING_RUNTIME_MESSAGE: &str = "The Antigravity CLI (agy) was not found. Install Antigravity CLI 1.5 or newer so `agy` is on PATH, or set a custom executable path in Providers Settings.";
/// How long a sent prompt may stay silent before its turn fails and agy is
/// restarted, as T3 Code's Antigravity flavor.
pub const PROMPT_INACTIVITY_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// The oldest `agy acp` Alera runs: 1.5 is the CLI runtime, steers with the
/// prompt and serves every ACP client.
pub const MIN_RUNTIME_RELEASE: [u64; 3] = [1, 5, 0];
/// The client identity sent in `initialize`. `agy acp` 1.5.1 offers every
/// model to every ACP client, so Alera no longer identifies as Zed.
pub const ANTIGRAVITY_CLIENT_NAME: &str = "alera";
pub const ANTIGRAVITY_CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why a runtime older than 1.5 cannot run, and what to install instead.
pub fn unsupported_runtime_message(version: &str) -> String {
    format!(
        "Antigravity {version} is no longer supported. Install Antigravity CLI 1.5 or newer and use `agy` (run `agy update` to upgrade); the 1.4 agy_acp_server runtime does not work with Alera."
    )
}

/// The native mode a session runs in. The 1.5 CLI rejects `yolo` and
/// `auto_edit`, so only Auto leaves `default`, and only when the session
/// lists agy's `auto` mode; Alera answers the rest from the runtime mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AntigravityPermissionMode {
    #[default]
    Default,
    Auto,
}

impl AntigravityPermissionMode {
    pub fn from_runtime_mode(mode: RuntimeMode) -> Result<Self, ProviderError> {
        match mode {
            RuntimeMode::Auto => Ok(Self::Auto),
            RuntimeMode::ApprovalRequired
            | RuntimeMode::AutoAcceptEdits
            | RuntimeMode::FullAccess => Ok(Self::Default),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone)]
pub struct AntigravityProviderConfig {
    pub executable: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: Option<PathBuf>,
    pub env: BTreeMap<OsString, OsString>,
    pub profile_dir: Option<PathBuf>,
    pub auth_method_id: String,
    pub instance_id: String,
    pub model: Option<String>,
    /// Model ids configured for the instance, written even when the session
    /// does not list them.
    pub custom_models: Vec<String>,
    pub runtime_mode: RuntimeMode,
    pub permission_mode: AntigravityPermissionMode,
    pub request_timeout: Duration,
    pub max_frame_bytes: usize,
    pub shutdown_timeout: Duration,
}

impl Default for AntigravityProviderConfig {
    fn default() -> Self {
        Self {
            executable: default_executable(),
            args: Vec::new(),
            cwd: None,
            env: BTreeMap::new(),
            profile_dir: None,
            auth_method_id: ANTIGRAVITY_AUTH_METHOD.to_owned(),
            instance_id: "antigravity-default".to_owned(),
            model: None,
            custom_models: Vec::new(),
            runtime_mode: RuntimeMode::ApprovalRequired,
            permission_mode: AntigravityPermissionMode::Default,
            request_timeout: Duration::from_secs(120),
            max_frame_bytes: 1024 * 1024,
            shutdown_timeout: Duration::from_secs(5),
        }
    }
}

impl AntigravityProviderConfig {
    pub fn validate(&self) -> Result<(), ProviderError> {
        if self.instance_id.trim().is_empty() {
            return Err(ProviderError::Validation(
                "instanceId must not be empty".into(),
            ));
        }
        if self.auth_method_id.trim().is_empty() {
            return Err(ProviderError::Validation(
                "authMethodId must not be empty".into(),
            ));
        }
        let inferred = self.effective_permission_mode()?;
        if self.permission_mode != AntigravityPermissionMode::Default
            && self.permission_mode != inferred
        {
            return Err(ProviderError::Validation(
                "permissionMode conflicts with runtimeMode".into(),
            ));
        }
        Ok(())
    }

    pub fn effective_permission_mode(&self) -> Result<AntigravityPermissionMode, ProviderError> {
        AntigravityPermissionMode::from_runtime_mode(self.runtime_mode)
    }

    /// The arguments `agy` runs with: `acp` with the profile's Gemini folder
    /// and the app data folder, then the configured arguments. Arguments that
    /// already start with `acp`, and a legacy `agy_acp_server` executable,
    /// keep exactly what was configured.
    pub fn spawn_args(&self) -> Vec<OsString> {
        let legacy = self
            .executable
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("agy_acp_server"));
        if legacy || self.args.first().is_some_and(|arg| arg == "acp") {
            return self.args.clone();
        }
        let mut args = vec![OsString::from("acp")];
        if let Some(root) = self.gemini_dir() {
            args.push(OsString::from("--gemini-dir"));
            args.push(root.into_os_string());
        }
        // The CLI joins this beneath the Gemini folder.
        args.push(OsString::from("--app-data-dir"));
        args.push(OsString::from(APP_DATA_DIR));
        args.extend(self.args.iter().cloned());
        args
    }

    /// The profile directory, else a configured `GEMINI_HOME`; with neither
    /// the CLI uses `~/.gemini`.
    fn gemini_dir(&self) -> Option<PathBuf> {
        self.profile_dir.clone().or_else(|| {
            self.env
                .get(std::ffi::OsStr::new(GEMINI_HOME_ENV))
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        })
    }

    pub fn effective_env(&self) -> BTreeMap<OsString, OsString> {
        let mut env = self.env.clone();
        if let Some(profile) = &self.profile_dir {
            env.entry(OsString::from(GEMINI_HOME_ENV))
                .or_insert_with(|| profile.as_os_str().to_owned());
            env.entry(OsString::from(FORCE_FILE_STORAGE_ENV))
                .or_insert_with(|| OsString::from("1"));
            let temp = profile.join("tmp");
            if cfg!(windows) {
                env.entry(OsString::from("TEMP"))
                    .or_insert_with(|| temp.as_os_str().to_owned());
                env.entry(OsString::from("TMP"))
                    .or_insert_with(|| temp.as_os_str().to_owned());
            } else {
                env.entry(OsString::from("TMPDIR"))
                    .or_insert_with(|| temp.as_os_str().to_owned());
            }
        }
        env
    }
}

fn default_executable() -> PathBuf {
    PathBuf::from("agy")
}
