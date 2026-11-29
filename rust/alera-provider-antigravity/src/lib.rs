//! Rust provider boundary for Antigravity's `agy acp` CLI runtime (1.5+).
//!
//! The proprietary Antigravity host is intentionally external. This crate
//! contains launch/auth policy and delegates ACP lifecycle handling to the
//! shared runtime.

mod child_events;
mod child_records;
#[cfg(test)]
mod child_records_tests;
#[cfg(test)]
mod child_testkit;
mod child_tools;
mod child_transcript;
#[cfg(test)]
mod child_transcript_tests;
mod child_work;
#[cfg(test)]
mod child_work_tests;
mod config;
mod goal;
mod models;
mod probe;
mod profile_links;
mod proto;
mod provider;
mod session_db;
mod session_files;
mod skills;
mod skills_config;
mod turn_failure;
mod turn_outcome;

pub use alera_provider_protocol;
pub use config::{
    unsupported_runtime_message, AntigravityPermissionMode, AntigravityProviderConfig,
    ANTIGRAVITY_AUTH_METHOD, ANTIGRAVITY_CLIENT_NAME, ANTIGRAVITY_CLIENT_VERSION, APP_DATA_DIR,
    FORCE_FILE_STORAGE_ENV, GEMINI_HOME_ENV, MIN_RUNTIME_RELEASE, MISSING_RUNTIME_MESSAGE,
    PROMPT_INACTIVITY_TIMEOUT,
};
pub use models::{
    models_from_session, thinking_from_options, AntigravityModel, AntigravityThinking,
};
pub use probe::{discover_models, probe_cwd, probe_models};
pub use profile_links::{link_user_config, link_user_config_at};
pub use provider::{spawn_error, AntigravityProvider};
pub use session_files::{profile_root, remove_session_files};
pub use skills::{antigravity_user_home, discover_skills, discover_skills_at, discover_skills_in};
