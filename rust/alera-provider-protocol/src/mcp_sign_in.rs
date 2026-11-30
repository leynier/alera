//! Signing one of the agent's own MCP servers in, as T3 Code 669d8941e2: a
//! `runtime.warning` whose payload carries [MCP_SIGN_IN_KEY] names a server
//! that needs an OAuth sign-in, `Provider::start_mcp_sign_in` starts the
//! agent's own login for it, and `mcp.oauth.completed` reports how it ended.
//! The agent keeps the credential; Alera never sees a code or token.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The `runtime.warning` payload key of a notice a sign-in clears:
/// `{"mcpSignIn": {"server": name}}`.
pub const MCP_SIGN_IN_KEY: &str = "mcpSignIn";

/// The longest MCP server name a sign-in accepts.
pub const MAX_MCP_SIGN_IN_SERVER: usize = 256;

/// What `Provider::start_mcp_sign_in` started.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSignInStart {
    /// The page to approve the sign-in on; `None` when the server needs no
    /// sign-in any more, as when another client already signed it in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization_url: Option<String>,
}

/// `mcp.oauth.completed`, as every adapter reports it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSignInCompleted {
    pub name: String,
    pub success: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl McpSignInCompleted {
    /// Reads a `mcp.oauth.completed` payload; `None` without a server name.
    pub fn from_payload(payload: &Value) -> Option<Self> {
        let name = payload
            .get("name")
            .or_else(|| payload.get("serverName"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())?;
        Some(Self {
            name: name.to_owned(),
            success: payload.get("success").and_then(Value::as_bool) == Some(true),
            error: payload
                .get("error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|error| !error.is_empty())
                .map(|error| error.chars().take(500).collect()),
        })
    }
}

/// The [MCP_SIGN_IN_KEY] value for [server].
pub fn mcp_sign_in_notice(server: &str) -> Value {
    json!({ "server": server })
}

/// The server a `runtime.warning` payload asks to sign in, if any.
pub fn mcp_sign_in_server(payload: &Value) -> Option<&str> {
    payload
        .get(MCP_SIGN_IN_KEY)?
        .get("server")?
        .as_str()
        .filter(|server| valid_mcp_sign_in_server(server))
}

/// A name a sign-in may carry: non-blank, bounded, with no control text.
pub fn valid_mcp_sign_in_server(server: &str) -> bool {
    !server.trim().is_empty()
        && server.len() <= MAX_MCP_SIGN_IN_SERVER
        && !server.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_completion_reads_codex_and_claude_payloads() {
        let codex = json!({"name": "docs", "success": false, "error": " denied "});
        assert_eq!(
            McpSignInCompleted::from_payload(&codex),
            Some(McpSignInCompleted {
                name: "docs".into(),
                success: false,
                error: Some("denied".into()),
            })
        );
        let claude = json!({"serverName": "linear", "success": true});
        assert!(McpSignInCompleted::from_payload(&claude).unwrap().success);
        assert_eq!(
            McpSignInCompleted::from_payload(&json!({"success": true})),
            None
        );
    }

    #[test]
    fn a_warning_names_the_server_it_signs_in() {
        let payload = json!({"message": "m", MCP_SIGN_IN_KEY: mcp_sign_in_notice("docs")});
        assert_eq!(mcp_sign_in_server(&payload), Some("docs"));
        assert_eq!(mcp_sign_in_server(&json!({"message": "m"})), None);
        let bad = json!({MCP_SIGN_IN_KEY: {"server": "a\nb"}});
        assert_eq!(mcp_sign_in_server(&bad), None);
    }
}
