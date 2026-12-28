use serde_json::Value;

use crate::terminal_host::host_error::{HostError, HostResult};

/// The file an action is about, exactly as the client sent it.
///
/// Only a request without the field means the whole workspace. Anything else is
/// passed on unchanged, for the action to accept or refuse.
pub(super) fn optional_action_path(payload: &Value, key: &str) -> HostResult<Option<String>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(path)) => Ok(Some(path.clone())),
        Some(_) => Err(HostError::format(format!("{key} must be a text."))),
    }
}
