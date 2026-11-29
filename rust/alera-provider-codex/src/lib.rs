//! Rust adapter for the Codex app-server JSON-lines protocol.
//!
//! The adapter keeps Codex's native thread, turn, item, and request ids in the
//! shared event envelope while exposing the caller-owned session identity to
//! the rest of Alera. A transport can be injected for deterministic tests;
//! production construction uses the bounded windowless child-process transport.

mod auto_review;
mod children;
mod compact;
mod config;
mod events;
mod failure;
mod feedback;
mod file_change_approvals;
mod goal;
mod goal_command;
mod goal_hold;
mod history;
mod image_generation;
mod lineage;
mod mcp;
mod mcp_sign_in;
mod mcp_startup;
mod payloads;
mod policy;
mod provider;
mod reasoning_effort;
mod responses;
mod rpc;
mod session_approvals;
mod skills;
mod startup_phase;
mod state;
mod stderr_excerpt;
mod thread_config;
mod usage;
mod wire;

pub use config::{CodexConfig, CodexProviderConfig};
pub use provider::CodexProvider;
pub use skills::probe_skills;
pub use stderr_excerpt::CodexProcess;

pub use alera_agent_transport::{JsonLineProcess, JsonTransport, MockTransport, ProcessConfig};
pub use alera_provider_protocol;
