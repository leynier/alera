//! T3 Code 669d8941e2's Codex MCP sign-in: `mcpServer/oauth/login` with the
//! session's thread, so Codex reconnects the server there once the browser
//! reaches its callback page, and reports `mcpServer/oauthLogin/completed`
//! (mapped to `mcp.oauth.completed`). Codex keeps the credential for every
//! thread of the same Codex home.
//!
//! Codex's callback page listens on the machine Codex runs on, which may not
//! be the browser's. A pasted address (`complete_mcp_sign_in`) is checked
//! against the login's own `redirect_uri` and `state`, delivered to that
//! loopback page from here, and settled by the same completion notification.

use crate::provider::CodexProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{
    is_loopback_url, oauth_callback_url, valid_mcp_sign_in_server, McpSignInCompleted,
    McpSignInFailure, McpSignInFinish, McpSignInStart, ProviderError,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

/// How long delivering a pasted address to Codex's callback page may take.
const DELIVERY_TIMEOUT: Duration = Duration::from_secs(10);
/// How long Codex may take to report the outcome once its page was reached.
const OUTCOME_TIMEOUT: Duration = Duration::from_secs(30);
/// Its listener closes once any browser reached it, so a refused delivery
/// may still have won; a short wait tells.
const UNDELIVERED_OUTCOME_TIMEOUT: Duration = Duration::from_secs(2);

/// A login Codex started, waiting for its callback page to be opened.
#[derive(Debug)]
struct McpSignIn {
    redirect_uri: String,
    state: String,
    /// `mcpServer/oauthLogin/completed`'s `success`, once it arrived.
    outcome: Option<bool>,
}

/// Started logins by server name: Codex signs a server in for every thread
/// of its home at once.
#[derive(Debug, Default)]
pub(crate) struct McpSignIns {
    started: HashMap<String, McpSignIn>,
}

impl McpSignIns {
    /// Records a login's outcome from its completion notification.
    pub(crate) fn observe_completed(&mut self, params: &Value) {
        let Some(completed) = McpSignInCompleted::from_payload(params) else {
            return;
        };
        if let Some(sign_in) = self.started.get_mut(&completed.name) {
            sign_in.outcome = Some(completed.success);
        }
    }

    fn remember(&mut self, server: &str, authorization_url: &str) {
        let Ok(url) = Url::parse(authorization_url) else {
            self.started.remove(server);
            return;
        };
        let param = |key: &str| {
            url.query_pairs()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.into_owned())
        };
        match (param("redirect_uri"), param("state")) {
            (Some(redirect_uri), Some(state)) => {
                self.started.insert(
                    server.to_owned(),
                    McpSignIn {
                        redirect_uri,
                        state,
                        outcome: None,
                    },
                );
            }
            _ => {
                self.started.remove(server);
            }
        }
    }

    fn settle(&mut self, server: &str) -> Option<McpSignInFinish> {
        let success = self.started.get(server)?.outcome?;
        self.started.remove(server);
        Some(if success {
            McpSignInFinish::SignedIn
        } else {
            McpSignInFinish::Failed(McpSignInFailure::Rejected)
        })
    }
}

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
        let url = url.to_owned();
        self.mcp_sign_ins.remember(server, &url);
        Ok(McpSignInStart {
            authorization_url: Some(url),
        })
    }

    pub(crate) async fn complete_mcp_sign_in_native(
        &mut self,
        server: &str,
        callback_url: &str,
    ) -> Result<McpSignInFinish, ProviderError> {
        self.ensure_open()?;
        if !valid_mcp_sign_in_server(server) {
            return Err(ProviderError::Validation("invalid MCP server name".into()));
        }
        // A browser on this machine may already have opened the page.
        if let Some(finish) = self.mcp_sign_ins.settle(server) {
            return Ok(finish);
        }
        let Some(sign_in) = self.mcp_sign_ins.started.get(server) else {
            return Ok(McpSignInFinish::Failed(McpSignInFailure::NotPending));
        };
        let Some(callback) =
            oauth_callback_url(callback_url, &sign_in.redirect_uri, &sign_in.state)
        else {
            return Ok(McpSignInFinish::Failed(McpSignInFailure::WrongAddress));
        };
        if !is_loopback_url(&callback) || callback.scheme() != "http" {
            return Ok(McpSignInFinish::Failed(
                McpSignInFailure::UnreachableCallback,
            ));
        }
        let delivered = deliver(&callback).await;
        let wait = if delivered {
            OUTCOME_TIMEOUT
        } else {
            UNDELIVERED_OUTCOME_TIMEOUT
        };
        self.await_mcp_sign_in_outcome(server, wait).await?;
        Ok(self
            .mcp_sign_ins
            .settle(server)
            .unwrap_or(McpSignInFinish::Failed(McpSignInFailure::TimedOut)))
    }

    /// Reads Codex until [server]'s login reports its outcome or [wait]
    /// passes, queueing every event on the way for `next_event`.
    async fn await_mcp_sign_in_outcome(
        &mut self,
        server: &str,
        wait: Duration,
    ) -> Result<(), ProviderError> {
        let deadline = tokio::time::Instant::now() + wait;
        while self
            .mcp_sign_ins
            .started
            .get(server)
            .is_some_and(|sign_in| sign_in.outcome.is_none())
        {
            let Ok(message) = tokio::time::timeout_at(deadline, self.transport.recv()).await else {
                return Ok(());
            };
            let Some(message) = message? else {
                return Ok(());
            };
            if self.absorb_skills_message(&message) {
                continue;
            }
            // No request is outstanding, so a response is a late one.
            if crate::wire::method(&message).is_none() {
                continue;
            }
            if self.answer_allowed_request(&message).await? {
                continue;
            }
            if self.queued_events.len() >= self.config.max_queued_events {
                return Err(ProviderError::InvalidState(
                    "Codex notification queue is full".into(),
                ));
            }
            if let Some(event) = crate::events::map_message(self, message)? {
                self.queued_events.push_back(event);
            }
        }
        Ok(())
    }
}

/// Opens Codex's loopback callback page with the pasted address, as the
/// browser would have; any HTTP answer means it arrived.
async fn deliver(callback: &Url) -> bool {
    let Some(port) = callback.port_or_known_default() else {
        return false;
    };
    let address = match callback.host() {
        Some(url::Host::Ipv4(ip)) => std::net::SocketAddr::from((ip, port)),
        Some(url::Host::Ipv6(ip)) => std::net::SocketAddr::from((ip, port)),
        Some(url::Host::Domain(_)) => std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        None => return false,
    };
    let target = &callback[url::Position::BeforePath..url::Position::AfterQuery];
    let host = &callback[url::Position::BeforeHost..url::Position::AfterPort];
    let request = format!("GET {target} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    let exchange = async {
        let mut stream = tokio::net::TcpStream::connect(address).await?;
        stream.write_all(request.as_bytes()).await?;
        let mut head = [0_u8; 12];
        let read = stream.read(&mut head).await?;
        std::io::Result::Ok(head[..read].starts_with(b"HTTP/"))
    };
    matches!(
        tokio::time::timeout(DELIVERY_TIMEOUT, exchange).await,
        Ok(Ok(true))
    )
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
