//! What a turn may carry beyond text: the provider's declared traits,
//! widened by what a live session negotiated (an ACP agent's
//! `promptCapabilities` and plan mode). The last negotiated set is kept
//! while the process restarts, and dropped when the chat switches agents.

use alera_provider_protocol::TurnInputCapabilities;
use serde_json::Value;

use super::provider_traits::provider_traits;
use super::session::ChatSession;

impl ChatSession {
    /// The live session's negotiated inputs, else the last ones it reported.
    fn negotiated_turn_inputs(&self) -> Option<TurnInputCapabilities> {
        self.provider
            .as_ref()
            .and_then(|provider| provider.turn_input_capabilities())
            .or(self.turn_inputs)
    }

    pub(super) fn remember_turn_inputs(&mut self) {
        if let Some(live) = self
            .provider
            .as_ref()
            .and_then(|provider| provider.turn_input_capabilities())
        {
            self.turn_inputs = Some(live);
        }
    }

    pub(super) fn accepts_interaction_mode(&self, mode: &str) -> bool {
        provider_traits(&self.header.provider)
            .is_some_and(|traits| traits.interaction_modes.contains(&mode))
            || (mode == "plan" && self.negotiated_turn_inputs().is_some_and(|live| live.plan))
    }

    fn accepts_images(&self) -> bool {
        provider_traits(&self.header.provider).is_some_and(|traits| traits.images)
            || self
                .negotiated_turn_inputs()
                .is_some_and(|live| live.images)
    }

    fn accepts_files(&self) -> bool {
        provider_traits(&self.header.provider).is_some_and(|traits| traits.files)
            || self.negotiated_turn_inputs().is_some_and(|live| live.files)
    }

    pub(super) fn accepts_attachments(&self) -> bool {
        self.accepts_images() || self.accepts_files()
    }

    /// Writes the negotiated inputs into the snapshot's capabilities.
    pub(super) fn apply_turn_input_capabilities(&mut self) {
        self.remember_turn_inputs();
        let images = self.accepts_images();
        let files = self.accepts_files();
        let plan = self.accepts_interaction_mode("plan");
        let capabilities = &mut self.header.session.capabilities;
        capabilities["images"] = Value::Bool(images);
        capabilities["files"] = Value::Bool(files);
        capabilities["attachments"] = Value::Bool(images || files);
        capabilities["plan"] = Value::Bool(plan);
    }
}
