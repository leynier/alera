//! Thin control-request wrappers of [`ClaudeClient`].

use super::ClaudeClient;
use crate::error::Result;
use serde_json::Value;

impl ClaudeClient {
    pub async fn interrupt(&self) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "interrupt" }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn set_permission_mode(&self, mode: impl Into<String>) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "set_permission_mode", "mode": mode.into() }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn set_model(&self, model: Option<String>) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "set_model", "model": model }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    /// Overlays session-scoped flag settings, as the TypeScript SDK's
    /// `applyFlagSettings`: `{"effortLevel": "high"}` sets the running
    /// session's effort, `null` returns a key to its default.
    pub async fn apply_flag_settings(&self, settings: Value) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "apply_flag_settings", "settings": settings }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn get_mcp_status(&self) -> Result<Value> {
        self.control_command(
            serde_json::json!({ "subtype": "mcp_status" }),
            self.options.initialize_timeout,
        )
        .await
    }

    /// Starts the CLI's OAuth sign-in for one of its MCP servers. The reply
    /// carries `authUrl` and `requiresUserAction`; the CLI never opens a
    /// browser itself.
    pub async fn mcp_authenticate(&self, server_name: impl Into<String>) -> Result<Value> {
        self.control_command(
            serde_json::json!({ "subtype": "mcp_authenticate", "serverName": server_name.into() }),
            self.options.initialize_timeout,
        )
        .await
    }

    /// Finishes an MCP server's OAuth sign-in with the address the browser
    /// was sent to after approval (`mcp_oauth_callback_url`); the CLI checks
    /// its state and runs the token exchange.
    pub async fn mcp_submit_oauth_callback_url(
        &self,
        server_name: impl Into<String>,
        callback_url: impl Into<String>,
    ) -> Result<()> {
        self.control_command(
            serde_json::json!({
                "subtype": "mcp_oauth_callback_url",
                "serverName": server_name.into(),
                "callbackUrl": callback_url.into(),
            }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn get_context_usage(&self) -> Result<Value> {
        self.control_command(
            serde_json::json!({ "subtype": "get_context_usage" }),
            self.options.initialize_timeout,
        )
        .await
    }

    pub async fn reconnect_mcp_server(&self, server_name: impl Into<String>) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "mcp_reconnect", "serverName": server_name.into() }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn toggle_mcp_server(
        &self,
        server_name: impl Into<String>,
        enabled: bool,
    ) -> Result<()> {
        self.control_command(serde_json::json!({ "subtype": "mcp_toggle", "serverName": server_name.into(), "enabled": enabled }), self.options.initialize_timeout).await.map(|_| ())
    }

    /// Names the session, as `/rename` does; `claude --resume` lists it so.
    pub async fn rename_session(&self, title: impl Into<String>) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "rename_session", "title": title.into(), "source": "host" }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }

    pub async fn stop_task(&self, task_id: impl Into<String>) -> Result<()> {
        self.control_command(
            serde_json::json!({ "subtype": "stop_task", "task_id": task_id.into() }),
            self.options.initialize_timeout,
        )
        .await
        .map(|_| ())
    }
}
