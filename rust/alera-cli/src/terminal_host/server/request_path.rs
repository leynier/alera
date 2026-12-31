use serde_json::Value;

use crate::terminal_host::host_error::{HostError, HostResult};

/// A path exactly as the client sent it. Spaces at its ends are part of the
/// name, and only a request without the field has no path.
pub(super) fn optional_path_key(payload: &Value, key: &str) -> HostResult<Option<String>> {
    match payload.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(path)) => Ok(Some(path.clone())),
        Some(_) => Err(HostError::format(format!("{key} must be a text."))),
    }
}
