//! `agentChat.mcpSignIn`, T3 Code 669d8941e2's `mcpSignIn.start`: the live
//! provider starts its own OAuth sign-in for the MCP server a notice named
//! and answers with the page to approve it on. The notice item carries the
//! sign-in in `data.mcpSignIn = {server, status, error?}`, where status is
//! `required`, `pending`, `signedIn` or `failed`; `mcp.oauth.completed`
//! settles it. The agent keeps the credential, so no code, token or callback
//! address ever reaches the runtime.

use alera_provider_protocol::{
    valid_mcp_sign_in_server, McpSignInCompleted, ProviderError, MCP_SIGN_IN_KEY,
};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::commands::{conflict, unsupported};
use super::ids::now;
use super::session::ChatSession;

/// The adapters that implement `Provider::start_mcp_sign_in`, known before a
/// provider runs so an idle chat answers for the right reason.
pub(super) fn signs_in_mcp_servers(provider: &str) -> bool {
    matches!(provider, "codex" | "claude")
}

/// The notice data of a server a sign-in clears.
pub(super) fn notice_data(server: &str) -> Value {
    json!({ MCP_SIGN_IN_KEY: { "server": server, "status": "required" } })
}

/// Whether the page the browser returns to after approval listens on the
/// agent's machine, so only a browser there can finish the sign-in. A URL
/// without a readable redirect is assumed to.
fn completes_on_host(url: &url::Url) -> bool {
    let Some(redirect) = url
        .query_pairs()
        .find(|(key, _)| key == "redirect_uri")
        .and_then(|(_, value)| url::Url::parse(&value).ok())
    else {
        return true;
    };
    match redirect.host() {
        Some(url::Host::Domain(host)) => host.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => true,
    }
}

impl ChatSession {
    pub(super) async fn start_mcp_sign_in(&mut self, server: String) -> HostResult<Value> {
        if !signs_in_mcp_servers(&self.header.provider) {
            return Err(unsupported(
                "This chat's agent can't sign MCP servers in from Alera.",
            ));
        }
        if !valid_mcp_sign_in_server(&server) {
            return Err(HostError::format("server must be an MCP server name"));
        }
        let provider = self.provider.as_mut().ok_or_else(provider_not_running)?;
        let result = provider.start_mcp_sign_in(&server).await;
        // A provider may queue what it read while it waited; poll it again.
        self.events_armed = true;
        let start = match result {
            Ok(start) => start,
            Err(ProviderError::Unsupported(_)) => {
                return Err(unsupported(
                    "This chat's agent can't sign MCP servers in from Alera.",
                ))
            }
            Err(ProviderError::Closed | ProviderError::InvalidState(_)) => {
                return Err(provider_not_running())
            }
            Err(error) => {
                // Provider errors can echo URLs or tokens; the client sees one line.
                tracing::warn!(chat_id = %self.header.chat_id, server = %server, error = %error, "mcp sign-in failed to start");
                return Err(sign_in_failed(&format!(
                    "The agent couldn't start the sign-in to {server}."
                )));
            }
        };
        let Some(authorization_url) = start.authorization_url else {
            self.settle_mcp_sign_in(&server, "signedIn", None).await;
            return Ok(json!({"authorizationUrl": null, "signedIn": true}));
        };
        let url = url::Url::parse(&authorization_url)
            .ok()
            .filter(|url| matches!(url.scheme(), "https" | "http"))
            .ok_or_else(|| {
                sign_in_failed(&format!(
                    "The agent returned a sign-in page for {server} that Alera can't open."
                ))
            })?;
        self.settle_mcp_sign_in(&server, "pending", None).await;
        Ok(json!({
            "authorizationUrl": authorization_url,
            "completesOnHost": completes_on_host(&url),
            "signedIn": false,
        }))
    }

    /// `mcp.oauth.completed`: the provider's outcome of a sign-in.
    pub(super) async fn apply_mcp_sign_in_completed(&mut self, payload: &Value) {
        let Some(completed) = McpSignInCompleted::from_payload(payload) else {
            return;
        };
        let status = if completed.success {
            "signedIn"
        } else {
            "failed"
        };
        self.settle_mcp_sign_in(&completed.name, status, completed.error.as_deref())
            .await;
    }

    /// Moves every loaded notice of [server] that is not signed in to
    /// [status]; a later notice that needs a sign-in again starts anew.
    async fn settle_mcp_sign_in(&mut self, server: &str, status: &str, error: Option<&str>) {
        let updated_at = now();
        let mut changed = Vec::new();
        for item in self.items.values_mut() {
            let Some(sign_in) = item
                .data
                .as_mut()
                .and_then(|data| data.get_mut(MCP_SIGN_IN_KEY))
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            if sign_in.get("server").and_then(Value::as_str) != Some(server)
                || sign_in.get("status").and_then(Value::as_str) == Some("signedIn")
            {
                continue;
            }
            sign_in.insert("status".into(), json!(status));
            match error {
                Some(error) => sign_in.insert("error".into(), json!(error)),
                None => sign_in.remove("error"),
            };
            item.updated_at = updated_at.clone();
            changed.push(item.item_id.clone());
        }
        if changed.is_empty() {
            return;
        }
        for item_id in &changed {
            self.pending.item(item_id);
        }
        self.schedule_flush().await;
    }
}

fn provider_not_running() -> HostError {
    conflict(
        "providerUnavailable",
        "The agent session has ended. Send a message, then sign in again.",
    )
}

fn sign_in_failed(detail: &str) -> HostError {
    conflict("mcpSignInFailed", detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codex_and_claude_sign_mcp_servers_in() {
        for provider in super::super::provider_traits::PROVIDERS {
            assert_eq!(
                signs_in_mcp_servers(provider),
                provider == "codex" || provider == "claude"
            );
        }
    }

    #[test]
    fn a_loopback_redirect_completes_only_on_the_host() {
        let page = |redirect: &str| {
            let mut url = url::Url::parse("https://auth.example/authorize").unwrap();
            url.query_pairs_mut().append_pair("redirect_uri", redirect);
            url
        };
        assert!(completes_on_host(&page("http://127.0.0.1:4567/callback")));
        assert!(completes_on_host(&page("http://localhost:4567/callback")));
        assert!(completes_on_host(&page("http://[::1]:4567/callback")));
        assert!(!completes_on_host(&page("https://callback.example/oauth")));
        assert!(completes_on_host(
            &url::Url::parse("https://auth.example/authorize").unwrap()
        ));
    }
}
