//! T3 Code 669d8941e2's Codex MCP sign-in: `mcpServer/oauth/login` with the
//! session's thread, so Codex reconnects the server there once the browser
//! reaches its callback page, and reports `mcpServer/oauthLogin/completed`
//! (mapped to `mcp.oauth.completed`). Codex keeps the credential for every
//! thread of the same Codex home.

use crate::provider::CodexProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{
    valid_mcp_sign_in_server, McpSignInCompleted, McpSignInStart, ProviderError,
};
use serde_json::{json, Value};

impl<T: JsonTransport> CodexProvider<T> {
    pub(crate) async fn start_mcp_sign_in_native(
        &mut self,
        server: &str,
    ) -> Result<McpSignInStart, ProviderError> {
        self.ensure_open()?;
        if !valid_mcp_sign_in_server(server) {
            return Err(ProviderError::Validation("invalid MCP server name".into()));
        }
        let thread_id = self
            .session
            .as_ref()
            .map(|session| session.native_thread_id.clone())
            .ok_or_else(|| ProviderError::InvalidState("start a Codex session first".into()))?;
        // A notice can outlive its problem, as when another client signed the
        // server in; an older Codex without the list still signs in.
        let status = self
            .call(
                "mcpServerStatus/list",
                json!({ "serverName": server, "threadId": thread_id, "detail": "toolsAndAuthOnly" }),
            )
            .await;
        if status
            .as_ref()
            .is_ok_and(|status| connected(status, server))
        {
            return Ok(McpSignInStart::default());
        }
        let response = self
            .call(
                "mcpServer/oauth/login",
                json!({ "name": server, "threadId": thread_id }),
            )
            .await?;
        let url = response
            .get("authorizationUrl")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty())
            .ok_or_else(|| {
                ProviderError::Protocol("Codex mcpServer/oauth/login returned no URL".into())
            })?;
        Ok(McpSignInStart {
            authorization_url: Some(url.to_owned()),
        })
    }
}

/// `mcpServer/oauthLogin/completed` as [McpSignInCompleted], so its `error`
/// reads as the sign-in's outcome rather than a runtime error.
pub(crate) fn completed_payload(params: &Value) -> Value {
    let Some(completed) = McpSignInCompleted::from_payload(params) else {
        return params.clone();
    };
    let mut payload = serde_json::to_value(completed).unwrap_or_else(|_| params.clone());
    if let Some(thread) = params.get("threadId").filter(|thread| thread.is_string()) {
        payload["threadId"] = thread.clone();
    }
    payload
}

fn connected(status: &Value, server: &str) -> bool {
    status
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|entry| {
            entry
                .get("name")
                .and_then(Value::as_str)
                .is_none_or(|name| name == server)
                && entry.get("runtimeStatus").and_then(Value::as_str) == Some("connected")
        })
}
