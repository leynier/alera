//! `agentChat.mcpSignIn`, T3 Code 669d8941e2's `mcpSignIn.start`: the live
//! provider starts its own OAuth sign-in for the MCP server a notice named
//! and answers with the page to approve it on. The notice item carries the
//! sign-in in `data.mcpSignIn = {server, status, error?}`, where status is
//! `required`, `pending`, `signedIn` or `failed`; `mcp.oauth.completed`
//! settles it. The agent keeps the credential and the runtime keeps no
//! code or token: `agentChat.mcpSignIn.complete` (T3 Code's
//! `mcpSignIn.complete`) passes the callback address the person pasted
//! straight to the live provider and drops it, for a browser that could not
//! reach the agent's own callback page.

use alera_provider_protocol::{
    valid_mcp_sign_in_server, McpSignInCompleted, McpSignInFailure, McpSignInFinish, ProviderError,
    MAX_MCP_SIGN_IN_CALLBACK, MCP_SIGN_IN_KEY,
};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::commands::{conflict, unsupported};
use super::ids::now;
use super::session::ChatSession;

/// The notices of each server that needs a sign-in, by item id. A finished
/// turn's items are written out and dropped from memory, so a sign-in loads
/// its notices back before it settles them.
#[derive(Debug, Default)]
pub(crate) struct McpSignInNotices(std::collections::HashMap<String, Vec<String>>);

/// The adapters that implement `Provider::start_mcp_sign_in`, known before a
/// provider runs so an idle chat answers for the right reason.
pub(super) fn signs_in_mcp_servers(provider: &str) -> bool {
    matches!(provider, "codex" | "claudeAgent")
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
    pub(super) fn track_mcp_sign_in_notice(&mut self, server: Option<String>, item_id: String) {
        if let Some(server) = server {
            let notices = self.mcp_sign_in_notices.0.entry(server).or_default();
            notices.push(item_id);
            // A server that keeps failing announces again on every resume.
            if notices.len() > 32 {
                notices.remove(0);
            }
        }
    }

    /// Loads [server]'s notices back into memory.
    async fn load_mcp_sign_in_notices(&mut self, server: &str) {
        let ids = self
            .mcp_sign_in_notices
            .0
            .get(server)
            .cloned()
            .unwrap_or_default();
        for item_id in ids {
            self.load_item(&item_id).await;
        }
    }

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

    pub(super) async fn complete_mcp_sign_in(
        &mut self,
        server: String,
        callback_url: String,
    ) -> HostResult<Value> {
        if !signs_in_mcp_servers(&self.header.provider) {
            return Err(unsupported(
                "This chat's agent can't sign MCP servers in from Alera.",
            ));
        }
        if !valid_mcp_sign_in_server(&server) {
            return Err(HostError::format("server must be an MCP server name"));
        }
        let pasted = callback_url.trim();
        if pasted.is_empty()
            || pasted.len() > MAX_MCP_SIGN_IN_CALLBACK
            || pasted.chars().any(char::is_control)
        {
            return Err(HostError::format(
                "callbackUrl must be the address the browser went to",
            ));
        }
        match self.mcp_sign_in_status(&server).await {
            Some("pending") => {}
            Some("signedIn") => return Ok(json!({"signedIn": true})),
            _ => return Err(sign_in_expired(&server)),
        }
        let provider = self.provider.as_mut().ok_or_else(provider_not_running)?;
        let result = provider.complete_mcp_sign_in(&server, pasted).await;
        self.events_armed = true;
        let failure = match result {
            Ok(McpSignInFinish::SignedIn) => {
                self.settle_mcp_sign_in(&server, "signedIn", None).await;
                return Ok(json!({"signedIn": true}));
            }
            Ok(McpSignInFinish::Failed(failure)) => failure,
            Err(ProviderError::Unsupported(_)) => {
                return Err(unsupported(
                    "This chat's agent can't sign MCP servers in from Alera.",
                ))
            }
            Err(ProviderError::Closed | ProviderError::InvalidState(_)) => {
                return Err(provider_not_running())
            }
            Err(error) => {
                // Provider errors can echo the address; the client sees one line.
                tracing::warn!(chat_id = %self.header.chat_id, server = %server, error = %error, "mcp sign-in failed to finish");
                return Err(sign_in_failed(&format!(
                    "The agent couldn't finish the sign-in to {server}."
                )));
            }
        };
        let (code, detail) = finish_failure(&server, failure);
        if !failure.keeps_sign_in() && failure != McpSignInFailure::UnreachableCallback {
            self.settle_mcp_sign_in(&server, "failed", Some(&detail))
                .await;
        }
        Err(conflict(code, &detail))
    }

    /// The most advanced status of the loaded notices of [server]: pending
    /// over signed in over the rest.
    async fn mcp_sign_in_status(&mut self, server: &str) -> Option<&'static str> {
        self.load_mcp_sign_in_notices(server).await;
        let mut found = None;
        for item in self.items.values() {
            let Some(sign_in) = item
                .data
                .as_ref()
                .and_then(|data| data.get(MCP_SIGN_IN_KEY))
                .filter(|sign_in| sign_in.get("server").and_then(Value::as_str) == Some(server))
            else {
                continue;
            };
            match sign_in.get("status").and_then(Value::as_str) {
                Some("pending") => return Some("pending"),
                Some("signedIn") => found = Some("signedIn"),
                _ => found = found.or(Some("other")),
            }
        }
        found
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
        self.load_mcp_sign_in_notices(server).await;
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

fn sign_in_expired(server: &str) -> HostError {
    conflict(
        "mcpSignInExpired",
        format!("This sign-in to {server} has ended. Start it again."),
    )
}

/// The error code and the line the person reads for [failure].
fn finish_failure(server: &str, failure: McpSignInFailure) -> (&'static str, String) {
    match failure {
        McpSignInFailure::NotPending => (
            "mcpSignInExpired",
            format!("This sign-in to {server} has ended. Start it again."),
        ),
        McpSignInFailure::WrongAddress => (
            "mcpSignInWrongAddress",
            "That isn't the address from this sign-in. Paste the whole address your browser \
             went to after you approved."
                .into(),
        ),
        McpSignInFailure::NotAccepted => (
            "mcpSignInWrongAddress",
            "The agent didn't accept that address. Paste the address your browser went to \
             after you approved, or start again."
                .into(),
        ),
        McpSignInFailure::UnreachableCallback => (
            "mcpSignInUnreachable",
            "The agent takes this sign-in at an address it can't reach from here. Finish it \
             in a browser on the machine running the agent."
                .into(),
        ),
        McpSignInFailure::Rejected => (
            "mcpSignInFailed",
            format!("{server} didn't accept the sign-in. Start it again."),
        ),
        McpSignInFailure::TimedOut => (
            "mcpSignInFailed",
            format!("The agent didn't finish the sign-in to {server}. Start it again."),
        ),
        McpSignInFailure::NotReconnected => (
            "mcpSignInFailed",
            format!(
                "Signed in, but {server} didn't reconnect. Restart the agent session to use it."
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_codex_and_claude_sign_mcp_servers_in() {
        let signing_in: Vec<&str> = super::super::provider_traits::PROVIDERS
            .into_iter()
            .filter(|provider| signs_in_mcp_servers(provider))
            .collect();
        assert_eq!(signing_in, ["codex", "claudeAgent"]);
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
