use alera_provider_protocol::{ProviderError, ReasoningEffortCapabilities};

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

pub(super) fn capabilities() -> ReasoningEffortCapabilities {
    ReasoningEffortCapabilities {
        session: true,
        turn: true,
        model_specific: true,
        values: EFFORTS.map(str::to_owned).to_vec(),
        session_wire_field: Some("ClaudeAgentOptions.effort -> --effort".into()),
        turn_wire_field: Some("apply_flag_settings.settings.effortLevel".into()),
    }
}

/// The levels Claude Code takes. Which of them a model supports comes from
/// the `supportedEffortLevels` it reports at initialize, and the host checks
/// a selection against those before it reaches this adapter.
pub(super) fn validate(effort: &str) -> Result<(), ProviderError> {
    if EFFORTS.contains(&effort) {
        Ok(())
    } else {
        Err(ProviderError::Unsupported(format!(
            "unsupported Claude reasoning effort: {effort}"
        )))
    }
}
