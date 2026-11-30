use serde_json::{json, Value};

use super::models::{DelegateInput, DelegateMode};
use crate::terminal_host::host_error::{HostError, HostResult};

/// The request a `delegate` receipt digests: what the caller asked, before
/// inheritance fills anything in.
pub(super) fn receipt_payload(input: &DelegateInput) -> Value {
    let mut payload = json!({
        "task": input.task,
        "title": input.title,
        "role": input.role,
        "notify": input.notify,
        "mode": match input.mode { DelegateMode::Async => "async", DelegateMode::Wait => "wait" },
        "waitSeconds": input.wait_seconds,
        "agent": {"providerInstanceId": input.agent.provider_instance_id, "model": input.agent.model, "options": input.agent.options},
        "runtimeMode": input.runtime_mode,
        "interactionMode": input.interaction_mode,
        "target": input.target.store_target(),
    });
    if let Some(parent) = &input.parent_chat_id {
        payload["parentChatId"] = json!(parent);
    }
    if let Some(schema) = &input.output_schema {
        payload["outputSchema"] = schema.clone();
    }
    payload
}

/// Only effort has a verified runtime validation and adapter mapping. Other
/// provider options cannot bypass the host's launch or permission policy.
pub(super) fn delegation_effort(options: Option<&Value>) -> HostResult<Option<String>> {
    let Some(options) = options.filter(|value| !value.is_null()) else {
        return Ok(None);
    };
    let object = options.as_object().ok_or_else(unsupported_options)?;
    if object.keys().any(|key| key != "reasoningEffort") {
        return Err(unsupported_options());
    }
    alera_provider_protocol::reasoning_effort(object)
        .map(|effort| effort.map(ToOwned::to_owned))
        .map_err(|_| {
            HostError::format("reasoningEffort must be a nonempty string of at most 128 bytes")
        })
}

fn unsupported_options() -> HostError {
    HostError::conflict(
        "unsupported",
        "Only verified reasoning effort is supported in agent options.",
        json!({}),
    )
}
