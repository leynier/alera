//! Claude Code adapter for Alera's provider protocol.
//!
//! The adapter keeps Claude's native session identifier separate from the
//! caller-owned thread and turn identifiers. It uses the Rust port of the
//! Claude Agent SDK for both process and injected transports.

mod claude_settings;
mod context_settings;
mod model_discovery;
mod provider;
mod skills;
mod transcript;

pub use claude_agent_sdk::{ClaudeAgentOptions, CLAUDE_HOST_SESSION_VARIABLES};
pub use claude_settings::{claude_auto_mode_limit, claude_settings_base_url, AutoModeLimit};
pub use model_discovery::{claude_reported_models, discover_claude_models};
pub use provider::{ClaudeProvider, ClaudeProviderConfig};
pub use skills::{
    claude_user_message_content, discover_skills, plan_claude_skill_dispatch,
    plan_claude_skill_dispatch_from, user_invocable_skills, ClaudeSkillDispatch,
};
pub use transcript::claude_session_has_no_conversation;
