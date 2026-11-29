//! T3 Code 669d8941e2's Claude MCP sign-in. Claude reports a server that
//! needs one only in its status: `system/init` lists it as `needs-auth`, or
//! as `pending` until it settles. The `mcp_authenticate` control request
//! starts the CLI's own OAuth flow, whose callback page listens on the
//! machine the CLI runs on; Claude reconnects the server when a browser
//! reaches it but says nothing, so `mcp_status` is polled until the server
//! connects, and that is reported as `mcp.oauth.completed`. When the browser
//! cannot reach that page (a phone, a remote host), the person pastes the
//! address it landed on: `mcp_oauth_callback_url` hands it to the CLI, which
//! checks its state and runs the exchange, then `mcp_reconnect` brings the
//! server up, which the CLI does not do after a pasted address.

use super::*;
use alera_provider_protocol::{
    mcp_sign_in_notice, pasted_url, valid_mcp_sign_in_server, McpSignInCompleted, McpSignInFailure,
    McpSignInFinish, McpSignInStart, MCP_SIGN_IN_KEY,
};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_secs(2);
const STATUS_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a server listed as `pending` at init is watched for `needs-auth`.
const SETTLE_WINDOW: Duration = Duration::from_secs(60);
/// How long a started sign-in waits for the browser.
const SIGN_IN_WINDOW: Duration = Duration::from_secs(10 * 60);
/// claude.ai connectors the user never connected report `needs-auth` too;
/// they are signed in on claude.ai.
const CLAUDE_AI_PREFIX: &str = "claude.ai ";

#[derive(Debug, Default)]
pub(crate) struct McpSignIns {
    /// Servers whose notice this session already showed.
    announced: HashSet<String>,
    /// Started sign-ins, by server, until their deadline.
    started: HashMap<String, Instant>,
    /// Watch `pending` servers until then.
    settle_until: Option<Instant>,
    next_poll: Option<Instant>,
}

impl McpSignIns {
    pub(crate) fn is_active(&self) -> bool {
        !self.started.is_empty() || self.settle_until.is_some()
    }

    pub(crate) fn next_poll(&self) -> tokio::time::Instant {
        tokio::time::Instant::from_std(
            self.next_poll
                .unwrap_or_else(|| Instant::now() + POLL_INTERVAL),
        )
    }

    fn schedule(&mut self) {
        self.next_poll = Some(Instant::now() + POLL_INTERVAL);
    }
}

/// Hands [callback_url] to the CLI unless a browser on this machine already
/// finished the sign-in on the CLI's own page.
async fn submit_callback(
    client: &ClaudeClient,
    server: &str,
    callback_url: &str,
    pending: bool,
) -> McpSignInFinish {
    let status = tokio::time::timeout(STATUS_TIMEOUT, client.get_mcp_status())
        .await
        .ok()
        .and_then(Result::ok);
    if status.as_ref().is_some_and(|status| {
        statuses(status)
            .iter()
            .any(|(name, status)| name == server && status == "connected")
    }) {
        return McpSignInFinish::SignedIn;
    }
    if !pending {
        return McpSignInFinish::Failed(McpSignInFailure::NotPending);
    }
    let Some(callback) = pasted_url(callback_url, "http") else {
        return McpSignInFinish::Failed(McpSignInFailure::WrongAddress);
    };
    if client
        .mcp_submit_oauth_callback_url(server, callback.as_str())
        .await
        .is_err()
    {
        return McpSignInFinish::Failed(McpSignInFailure::NotAccepted);
    }
    if client.reconnect_mcp_server(server).await.is_err() {
        return McpSignInFinish::Failed(McpSignInFailure::NotReconnected);
    }
    McpSignInFinish::SignedIn
}

/// The servers of a status list: `system/init`'s `mcp_servers` or the
/// `mcp_status` answer's `mcpServers`, as `(name, status)`.
fn statuses(value: &Value) -> Vec<(String, String)> {
    let list = value
        .get("mcp_servers")
        .or_else(|| value.get("mcpServers"))
        .unwrap_or(value);
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|server| {
            Some((
                server.get("name")?.as_str()?.to_owned(),
                server.get("status")?.as_str()?.to_owned(),
            ))
        })
        .collect()
}

fn signs_in_here(name: &str) -> bool {
    !name.starts_with(CLAUDE_AI_PREFIX) && valid_mcp_sign_in_server(name)
}

impl ClaudeProvider {
    /// Notices for the `needs-auth` servers `system/init` lists, and a watch
    /// on the ones still `pending`.
    pub(super) fn observe_init_mcp_servers(&mut self, payload: &Value) -> Vec<ProviderEvent> {
        let servers = statuses(payload);
        if servers
            .iter()
            .any(|(name, status)| status == "pending" && signs_in_here(name))
        {
            self.mcp_sign_ins.settle_until = Some(Instant::now() + SETTLE_WINDOW);
            self.mcp_sign_ins.schedule();
        }
        self.announce_mcp_sign_ins(&servers)
    }

    fn announce_mcp_sign_ins(&mut self, servers: &[(String, String)]) -> Vec<ProviderEvent> {
        let mut events = Vec::new();
        for (name, status) in servers {
            if status != "needs-auth"
                || !signs_in_here(name)
                || self.mcp_sign_ins.started.contains_key(name)
                || !self.mcp_sign_ins.announced.insert(name.clone())
            {
                continue;
            }
            let payload = json!({
                "message": format!("MCP server {name} needs a sign-in before Claude can use it."),
                "detail": { "mcpServer": name },
                MCP_SIGN_IN_KEY: mcp_sign_in_notice(name),
            });
            events.push(self.event(
                EventKind::RuntimeWarning,
                payload.clone(),
                self.raw("mcp_sign_in", payload),
            ));
        }
        events
    }

    /// `mcp_authenticate`: the page to approve on, or `None` when Claude
    /// signed the server in without one.
    pub(super) async fn start_native_mcp_sign_in(
        &mut self,
        server: &str,
    ) -> Result<McpSignInStart, ProviderError> {
        if self.session.is_none() || self.closed {
            return Err(ProviderError::InvalidState(
                "session has not started".into(),
            ));
        }
        if !valid_mcp_sign_in_server(server) {
            return Err(ProviderError::Validation("invalid MCP server name".into()));
        }
        let reply = self
            .client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?
            .mcp_authenticate(server)
            .await
            .map_err(sdk_error)?;
        let url = reply
            .get("authUrl")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|url| !url.is_empty());
        let needs_user = reply.get("requiresUserAction").and_then(Value::as_bool) == Some(true);
        let Some(url) = url.filter(|_| needs_user) else {
            return Ok(McpSignInStart::default());
        };
        self.mcp_sign_ins
            .started
            .insert(server.to_owned(), Instant::now() + SIGN_IN_WINDOW);
        self.mcp_sign_ins.schedule();
        Ok(McpSignInStart {
            authorization_url: Some(url.to_owned()),
        })
    }

    /// `mcp_oauth_callback_url` with the address the browser landed on, for
    /// a sign-in [Self::start_native_mcp_sign_in] started.
    pub(super) async fn complete_native_mcp_sign_in(
        &mut self,
        server: &str,
        callback_url: &str,
    ) -> Result<McpSignInFinish, ProviderError> {
        if self.session.is_none() || self.closed {
            return Err(ProviderError::InvalidState(
                "session has not started".into(),
            ));
        }
        if !valid_mcp_sign_in_server(server) {
            return Err(ProviderError::Validation("invalid MCP server name".into()));
        }
        let pending = self
            .mcp_sign_ins
            .started
            .get(server)
            .is_some_and(|deadline| *deadline > Instant::now());
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?;
        let finish = submit_callback(client, server, callback_url, pending).await;
        // Signed in, even when the server did not reconnect: the poll would
        // otherwise wait for a connection that never comes.
        if matches!(
            finish,
            McpSignInFinish::SignedIn | McpSignInFinish::Failed(McpSignInFailure::NotReconnected)
        ) {
            self.finish_mcp_sign_in(server);
        }
        Ok(finish)
    }

    /// Stops watching [server]'s sign-in; a later `needs-auth` (an expired
    /// token) may announce it again.
    fn finish_mcp_sign_in(&mut self, server: &str) {
        self.mcp_sign_ins.started.remove(server);
        self.mcp_sign_ins.announced.remove(server);
    }

    /// One `mcp_status` read: settles started sign-ins and announces servers
    /// that turned out to need one.
    pub(super) async fn poll_mcp_sign_ins(&mut self) -> Vec<ProviderEvent> {
        self.mcp_sign_ins.schedule();
        let now = Instant::now();
        if self
            .mcp_sign_ins
            .settle_until
            .is_some_and(|until| until <= now)
        {
            self.mcp_sign_ins.settle_until = None;
        }
        let status = match &self.client {
            Some(client) => tokio::time::timeout(STATUS_TIMEOUT, client.get_mcp_status())
                .await
                .ok()
                .and_then(Result::ok),
            None => None,
        };
        let servers = status.as_ref().map(statuses).unwrap_or_default();
        let mut events = Vec::new();
        let started: Vec<(String, Instant)> = self
            .mcp_sign_ins
            .started
            .iter()
            .map(|(name, deadline)| (name.clone(), *deadline))
            .collect();
        for (name, deadline) in started {
            let connected = servers
                .iter()
                .any(|(server, status)| *server == name && status == "connected");
            let completed = if connected {
                McpSignInCompleted {
                    name: name.clone(),
                    success: true,
                    error: None,
                }
            } else if deadline <= now {
                McpSignInCompleted {
                    name: name.clone(),
                    success: false,
                    error: Some("The sign-in did not finish in time. Start it again.".into()),
                }
            } else {
                continue;
            };
            self.finish_mcp_sign_in(&name);
            let payload = serde_json::to_value(&completed).unwrap_or(Value::Null);
            events.push(self.event(
                EventKind::McpOauthCompleted,
                payload.clone(),
                self.raw("mcp_sign_in", payload),
            ));
        }
        if self.mcp_sign_ins.settle_until.is_some() {
            if !servers.is_empty()
                && !servers
                    .iter()
                    .any(|(name, status)| status == "pending" && signs_in_here(name))
            {
                self.mcp_sign_ins.settle_until = None;
            }
            events.extend(self.announce_mcp_sign_ins(&servers));
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lists_read_init_and_status_answers() {
        let init = json!({"mcp_servers": [{"name": "docs", "status": "needs-auth"}]});
        assert_eq!(statuses(&init), [("docs".into(), "needs-auth".into())]);
        let status = json!({"mcpServers": [{"name": "a", "status": "connected"}, {"name": 1}]});
        assert_eq!(statuses(&status), [("a".into(), "connected".into())]);
    }

    #[test]
    fn claude_ai_connectors_sign_in_on_claude_ai() {
        assert!(!signs_in_here("claude.ai Gmail"));
        assert!(signs_in_here("linear"));
    }
}
