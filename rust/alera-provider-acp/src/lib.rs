//! Shared provider adapter for Agent Client Protocol runtimes.

mod antigravity_background;
mod antigravity_policy;
mod antigravity_questions;
mod antigravity_subagents;
mod antigravity_tools;
mod attachments;
mod config;
mod construction;
mod form_questions;
mod mapping;
mod mapping_turn;
mod mapping_values;
mod mcp;
mod model_inventory;
mod model_selection;
mod native_children;
mod native_children_route;
mod permission_payload;
mod plan_mode;
mod plans;
mod policy;
mod prompt_lifecycle;
mod prompt_watch;
mod provider;
mod questions;
mod reasoning_effort;
mod registry_commands;
mod respond;
mod runtime_response;
mod session_notice;
mod state;
mod steering;
mod tool_call_fields;
mod tool_call_merge;
mod tracked_tool_calls;
mod transport;
mod turn_start;
mod usage;

pub use agent_client_protocol;
pub use agent_client_protocol::{AcpClientRequestHandler, AcpRequestHandlerContext};
pub use alera_agent_transport;
pub use alera_provider_protocol;
pub use antigravity_subagents::antigravity_subagent_launches;
pub use config::{AcpFlavor, AcpProviderConfig, AcpSpawnConfig};
pub use prompt_watch::ACP_TICK_EVENT;
pub use provider::AcpProvider;
pub use reasoning_effort::{config_reasoning_efforts, default_config_reasoning_effort};
pub use steering::parse_agent_release;
pub use transport::BoxedTransport;
pub type BoxedAcpProvider = AcpProvider<BoxedTransport>;

/// The chat item payload an ACP `tool_call` update maps to, for adapters that
/// read tool calls from somewhere other than the wire (Antigravity's child
/// transcripts).
pub fn tool_item_payload(update: &serde_json::Value) -> serde_json::Value {
    mapping_values::tool_payload(update, mapping_values::is_mcp_tool_call(update))
}
