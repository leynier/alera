//! What a live session takes in a turn beyond text, for agents that
//! negotiate it at startup (ACP's `promptCapabilities` and session modes).
//! Providers whose input is fixed report nothing and keep their declared
//! traits.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnInputCapabilities {
    /// Image attachments reach the agent as images.
    pub images: bool,
    /// File attachments reach the agent as content or resource links; every
    /// attachment is also named by its saved path in the prompt.
    pub files: bool,
    /// A plan turn switches the agent into its own plan mode.
    pub plan: bool,
}
