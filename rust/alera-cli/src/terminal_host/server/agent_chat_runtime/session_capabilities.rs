//! The capabilities a snapshot advertises: the provider's declared traits,
//! what the live process reports, and what the host adds on its own.

use serde_json::Value;

use super::session::ChatSession;

impl ChatSession {
    pub(super) fn refresh_capabilities(&mut self) {
        self.header.session.capabilities = super::provider_traits::capabilities_json(
            &self.header.provider,
            self.live_caps.as_ref(),
        );
        self.header.session.capabilities["rollback"] = Value::Bool(false);
        self.header.session.capabilities["transcriptFork"] = Value::Bool(true);
        self.header.session.capabilities["transcriptRewind"] = Value::Bool(true);
        self.header.session.capabilities["approvalHistory"] = Value::Bool(true);
        self.header.session.capabilities["turnDiff"] = Value::Bool(true);
        let native = self
            .provider
            .as_ref()
            .map(|provider| provider.native_history_capabilities())
            .unwrap_or_default();
        self.header.session.capabilities["nativeHistory"] = serde_json::json!({
            "forkAtTurn":native.fork_at_turn,"forkAtMessage":false,
            "rollbackRemoveTurns":false,"rollbackBeforeTurn":native.rollback_before_turn,
            "rewindFiles":native.rewind_files,
            "fileCheckpointing":native.file_checkpointing || self.header.provider == "claudeAgent",
        });
        self.header.session.capabilities["rollback"] = Value::Bool(native.rollback_before_turn);
        if let Some(provider) = self.provider.as_ref() {
            // ACP agents stop a native child session only once it negotiated them.
            if provider.subagent_capabilities().stop {
                self.header.session.capabilities["stopSubagent"] = Value::Bool(true);
            }
            self.header.session.capabilities["reasoningEffort"] =
                super::wire::json(&provider.reasoning_effort_capabilities());
        }
        self.apply_turn_input_capabilities();
    }
}
