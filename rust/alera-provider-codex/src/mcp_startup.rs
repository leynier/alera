//! One thread notice per Codex MCP server that fails to start, as T3 Code
//! 5c6f2f1229 and 5873a7a76e. Codex restarts a thread's MCP servers on every
//! resume, and Alera releases an idle app-server, so a server that keeps
//! failing would repeat its notice; the notices shown live for the process,
//! keyed by native thread, until the server starts.

use crate::provider::CodexProvider;
use alera_provider_protocol::{
    mcp_sign_in_notice, EventKind, ProviderEvent, ProviderKind, RawEvent, MCP_SIGN_IN_KEY,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const METHOD: &str = "mcpServer/startupStatus/updated";
const MAX_THREADS: usize = 1000;

type Shown = HashMap<String, HashMap<String, String>>;

fn shown() -> &'static Mutex<Shown> {
    static SHOWN: OnceLock<Mutex<Shown>> = OnceLock::new();
    SHOWN.get_or_init(Default::default)
}

/// Whether [message] for [server] on [thread] is new, remembering it; a
/// `None` message forgets the server because it started.
fn record(thread: &str, server: &str, message: Option<&str>) -> bool {
    let mut shown = shown()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(message) = message else {
        if let Some(servers) = shown.get_mut(thread) {
            servers.remove(server);
        }
        return false;
    };
    if shown.len() >= MAX_THREADS && !shown.contains_key(thread) {
        shown.clear();
    }
    let servers = shown.entry(thread.to_owned()).or_default();
    if servers.get(server).map(String::as_str) == Some(message) {
        return false;
    }
    servers.insert(server.to_owned(), message.to_owned());
    true
}

/// T3 Code's `codexMcpStartupNeedsSignIn`: Codex names an expired sign-in,
/// but a missing one only in text that says to run `codex mcp login`.
fn needs_sign_in(params: &Value) -> bool {
    params.get("failureReason").and_then(Value::as_str) == Some("reauthenticationRequired")
        || params
            .get("error")
            .and_then(|error| error.as_str().or_else(|| error.get("message")?.as_str()))
            .is_some_and(|error| error.contains("mcp login"))
}

impl<T> CodexProvider<T> {
    /// The notice for a startup status of the session's own thread that
    /// reports a failure not shown yet.
    pub(crate) fn mcp_startup_notice(&self, method: &str, params: &Value) -> Option<ProviderEvent> {
        if method != METHOD {
            return None;
        }
        let session = self.session.as_ref()?;
        let thread = params
            .get("threadId")
            .and_then(Value::as_str)
            .unwrap_or(&session.native_thread_id);
        if thread != session.native_thread_id {
            return None;
        }
        let server = params.get("name").and_then(Value::as_str)?;
        let status = params.get("status").and_then(Value::as_str)?;
        if status != "failed" {
            if status == "ready" {
                record(thread, server, None);
            }
            return None;
        }
        let error = params
            .get("error")
            .and_then(|error| error.as_str().or_else(|| error.get("message")?.as_str()))
            .map(str::trim)
            .filter(|error| !error.is_empty());
        let message = match error {
            Some(error) => format!("MCP server {server} failed to start: {error}"),
            None => format!("MCP server {server} failed to start."),
        };
        if !record(thread, server, Some(&message)) {
            return None;
        }
        let mut payload = json!({ "message": message, "detail": { "mcpServer": server } });
        if needs_sign_in(params) {
            payload[MCP_SIGN_IN_KEY] = mcp_sign_in_notice(server);
        }
        let mut event = ProviderEvent::new(
            ProviderKind::Codex,
            self.config.instance_id.clone(),
            session.thread_id.clone(),
            EventKind::RuntimeWarning,
            payload.clone(),
            Some(RawEvent {
                source: "alera.codex.mcp-startup".into(),
                method: Some(METHOD.into()),
                message_type: Some("notification".into()),
                payload,
            }),
        );
        event.turn_id = session.active_turn_id.clone();
        Some(event)
    }
}

#[cfg(test)]
mod tests {
    use super::{needs_sign_in, record};
    use serde_json::json;

    #[test]
    fn a_failure_needs_a_sign_in_when_codex_says_so() {
        assert!(needs_sign_in(
            &json!({"failureReason": "reauthenticationRequired"})
        ));
        assert!(needs_sign_in(&json!({
            "error": "Run `codex mcp login docs` to sign in."
        })));
        assert!(!needs_sign_in(&json!({"error": "spawn failed"})));
    }

    #[test]
    fn a_failure_is_shown_once_until_the_server_starts() {
        let thread = format!("thread-{}", std::process::id());
        assert!(record(
            &thread,
            "docs",
            Some("MCP server docs failed to start: boom")
        ));
        assert!(!record(
            &thread,
            "docs",
            Some("MCP server docs failed to start: boom")
        ));
        assert!(record(
            &thread,
            "docs",
            Some("MCP server docs failed to start: other")
        ));
        assert!(record(
            &thread,
            "search",
            Some("MCP server search failed to start.")
        ));
        record(&thread, "docs", None);
        assert!(record(
            &thread,
            "docs",
            Some("MCP server docs failed to start: other")
        ));
    }
}
