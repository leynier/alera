//! The remote host a message came from, kept with it and shown to its reader.

use serde_json::{json, Value};

use super::orchestration_validation::optional_string;
use super::ServerActor;

impl ServerActor {
    /// `{surface: "host", hostId, hostName}` for a request a remote host
    /// forwarded. The link says which host it is, not the payload.
    pub(super) async fn remote_host_origin(&self, payload: &Value) -> Option<Value> {
        let host_id = optional_string(payload, "originHostId")?;
        let name = self
            .runtime_store
            .find_ssh_target(&host_id)
            .await
            .ok()
            .flatten()
            .map(|target| target.alias)
            .filter(|alias| !alias.trim().is_empty())
            .unwrap_or_else(|| host_id.clone());
        Some(json!({"surface": "host", "hostId": host_id, "hostName": name}))
    }

    pub(super) async fn remote_message_meta(&self, payload: &Value) -> Option<String> {
        self.remote_host_origin(payload)
            .await
            .map(|origin| json!({ "origin": origin }).to_string())
    }
}
