//! `chatOrchestration.capabilities`: providers and their models, runtime
//! modes, the caller's own settings and, for this computer, its load
//! (`machine`, see `resources/machine_load.rs`).

use serde_json::{json, Value};

use crate::terminal_host::host_error::HostResult;

use super::authorization::{modes_at_or_below, OrchestrationCaller};
use super::capability_models::{shorten_models, CallerModel};
use super::service::ChatOrchestrationService;

impl ChatOrchestrationService {
    /// Whether capabilities describe this computer, so its load applies:
    /// no host or the local one, and a workspace that lives here.
    async fn local_target(&self, workspace_id: Option<&str>, host_id: Option<&str>) -> bool {
        let local = alera_core::runtime::LOCAL_HOST_ID;
        if host_id.is_some_and(|host| host != local) {
            return false;
        }
        match workspace_id {
            None => true,
            Some(id) => matches!(
                self.store.find_workspace(id).await,
                Ok(Some(workspace)) if workspace.host_id == local
            ),
        }
    }

    pub(super) async fn capabilities(
        &self,
        workspace_id: Option<String>,
        host_id: Option<String>,
        search: Option<String>,
        caller: &OrchestrationCaller,
    ) -> HostResult<Value> {
        let mut value = self
            .runtime
            .providers_for_host(workspace_id.as_deref(), host_id.as_deref(), false)
            .await?;
        if let Some(providers) = value.get_mut("providers").and_then(Value::as_array_mut) {
            for provider in providers {
                let supported = provider
                    .get("capabilities")
                    .and_then(|caps| caps.get("mcpInjection"))
                    .and_then(|mcp| mcp.get("stdio"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                provider["orchestration"] = json!({
                    "supported": supported,
                    "reason": (!supported).then_some("provider cannot receive the orchestration MCP server"),
                });
            }
        }
        value["maxWaitSeconds"] = json!(super::MAX_WAIT_SECONDS);
        if self
            .local_target(workspace_id.as_deref(), host_id.as_deref())
            .await
        {
            if let Ok(machine) =
                tokio::task::spawn_blocking(crate::terminal_host::resources::machine_load).await
            {
                value["machine"] = machine;
            }
        }
        value["runtimeModes"] = json!([
            "approval-required",
            "auto-accept-edits",
            "auto",
            "full-access"
        ]);
        value["ceilingRuntimeModes"] = json!(caller
            .bound
            .as_ref()
            .map(|bound| modes_at_or_below(&bound.runtime_mode))
            .unwrap_or_else(|| vec![
                "approval-required",
                "auto-accept-edits",
                "auto",
                "full-access"
            ]));
        let mut own = None;
        if let Some(bound) = &caller.bound {
            value["caller"] = json!({
                "chatId": bound.chat_id,
                "runtimeMode": bound.runtime_mode,
            });
            if let Ok(snapshot) = self.runtime.snapshot(&bound.chat_id).await {
                value["caller"]["providerInstanceId"] = snapshot["providerInstanceId"].clone();
                value["caller"]["model"] = snapshot["session"]["model"].clone();
                value["caller"]["reasoningEffort"] = snapshot["session"]["reasoningEffort"].clone();
                own = Some(snapshot);
            }
        }
        // Agents get a short list per provider; a person keeps the full
        // catalog the delegate dialog needs unless they search.
        if caller.bound.is_some() || search.is_some() {
            let preferences = self
                .store
                .agent_chat_preferences()
                .await
                .unwrap_or(Value::Null);
            let caller_model = own.as_ref().map(|snapshot| CallerModel {
                provider_instance_id: snapshot["providerInstanceId"].as_str().unwrap_or_default(),
                model: snapshot["session"]["model"].as_str(),
            });
            if let Some(providers) = value.get_mut("providers").and_then(Value::as_array_mut) {
                shorten_models(
                    providers,
                    &preferences,
                    caller_model.as_ref(),
                    search.as_deref(),
                );
            }
        }
        Ok(value)
    }
}
