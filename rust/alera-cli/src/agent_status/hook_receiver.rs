use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;

use axum::body::{to_bytes, Body};
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::post;
use axum::Router;
use serde_json::Value;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::terminal_host::server::{ServerCommand, ServerInbox};

const TOKEN_HEADER: &str = "X-Alera-Agent-Hook-Token";
/// Where the receiver records the reporting agent's process id in the payload.
pub const AGENT_PID_PAYLOAD_KEY: &str = "aleraAgentPid";
/// Where the receiver records that the hook ran inside tmux, screen or zellij.
pub const MULTIPLEXER_PAYLOAD_KEY: &str = "aleraMultiplexer";
const REQUEST_MAX_BYTES: usize = 1_000_000;
const SUPPORTED_AGENTS: [&str; 11] = [
    "codex",
    "claude",
    "copilot",
    "cursor",
    "agy",
    "opencode",
    // Route of the OpenCode 2 plugin older Alera versions installed; its events
    // are reported as `opencode`.
    "opencode2",
    "pi",
    "amp",
    "grok",
    "fx",
];

pub fn is_supported_hook_agent(agent: &str) -> bool {
    SUPPORTED_AGENTS.contains(&agent)
}

#[derive(Debug, Clone)]
pub struct AgentHookEvent {
    pub terminal_session_id: String,
    pub workspace_id: String,
    pub tab_id: String,
    pub agent_type: String,
    pub payload: Value,
    pub event_name: Option<String>,
}

#[derive(Clone)]
struct HookState {
    token: String,
    inbox: ServerInbox,
}

pub async fn start_hook_receiver(runtime_dir: &Path, inbox: ServerInbox) -> anyhow::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let port = listener.local_addr()?.port();
    let token = Uuid::new_v4().to_string();
    write_endpoint_file(runtime_dir, port, &token)?;
    let state = HookState { token, inbox };
    let app = Router::new()
        .route("/hook/{agent}", post(handle_hook))
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    Ok(port)
}

async fn handle_hook(
    AxumPath(agent): AxumPath<String>,
    State(state): State<HookState>,
    request: Request<Body>,
) -> StatusCode {
    if !SUPPORTED_AGENTS.contains(&agent.as_str()) || !valid_token(request.headers(), &state.token)
    {
        return StatusCode::FORBIDDEN;
    }
    let content_type = request
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let body = match to_bytes(request.into_body(), REQUEST_MAX_BYTES).await {
        Ok(body) => body,
        Err(_) => return StatusCode::NO_CONTENT,
    };
    let Some(event) = parse_hook_event(&agent, &content_type, &body) else {
        return StatusCode::NO_CONTENT;
    };
    let _ = state
        .inbox
        .send_wait(ServerCommand::AgentHookEvent {
            event,
            relayed_from: None,
        })
        .await;
    StatusCode::NO_CONTENT
}

fn valid_token(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get(TOKEN_HEADER)
        .and_then(|value| value.to_str().ok())
        == Some(expected)
}

fn parse_hook_event(agent: &str, content_type: &str, body: &[u8]) -> Option<AgentHookEvent> {
    let text = String::from_utf8_lossy(body);
    let decoded = if text.trim().is_empty() {
        Value::Object(Default::default())
    } else if content_type.contains("application/x-www-form-urlencoded") {
        let form: HashMap<String, String> = serde_urlencoded::from_str(&text).ok()?;
        serde_json::to_value(form).ok()?
    } else {
        serde_json::from_str(&text).ok()?
    };
    let record = decoded.as_object()?;
    let mut payload = match record.get("payload")? {
        Value::Object(_) => record.get("payload")?.clone(),
        Value::String(raw) => serde_json::from_str(raw).ok()?,
        _ => return None,
    };
    if let Some(dir) = optional_string(record.get("claudeConfigDir")) {
        if let Some(object) = payload.as_object_mut() {
            object.insert("claudeConfigDir".to_string(), Value::String(dir));
        }
    }
    if let Some(pid) =
        optional_string(record.get("agentPid")).and_then(|pid| pid.parse::<u32>().ok())
    {
        if let Some(object) = payload.as_object_mut() {
            object.insert(AGENT_PID_PAYLOAD_KEY.to_string(), Value::from(pid));
        }
    }
    if let Some(multiplexer) = optional_string(record.get("multiplexer")) {
        if let Some(object) = payload.as_object_mut() {
            object.insert(
                MULTIPLEXER_PAYLOAD_KEY.to_string(),
                Value::String(multiplexer),
            );
        }
    }
    let payload_record = payload.as_object()?;
    let event_name = optional_string(record.get("hookEventName"))
        .or_else(|| optional_string(record.get("hook_event_name")))
        .or_else(|| optional_string(payload_record.get("hook_event_name")))
        .or_else(|| optional_string(payload_record.get("hookEventName")))
        .or_else(|| optional_string(payload_record.get("hook_type")))
        .or_else(|| optional_string(payload_record.get("hookType")));
    Some(AgentHookEvent {
        terminal_session_id: required_string(record.get("terminalSessionId"))?,
        workspace_id: required_string(record.get("workspaceId"))?,
        tab_id: required_string(record.get("tabId"))?,
        agent_type: alera_core::runtime::canonical_agent_type(agent).to_string(),
        payload,
        event_name,
    })
}

fn required_string(value: Option<&Value>) -> Option<String> {
    optional_string(value)
}

fn optional_string(value: Option<&Value>) -> Option<String> {
    let value = value?.as_str()?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

fn write_endpoint_file(runtime_dir: &Path, port: u16, token: &str) -> anyhow::Result<()> {
    let directory = runtime_dir.join("agent-hooks");
    std::fs::create_dir_all(&directory)?;
    #[cfg(windows)]
    let (path, contents) = (
        directory.join("endpoint.cmd"),
        format!(
            "set ALERA_AGENT_HOOK_PORT={port}\r\nset ALERA_AGENT_HOOK_TOKEN={token}\r\nset ALERA_AGENT_HOOK_VERSION=1\r\n"
        ),
    );
    #[cfg(not(windows))]
    let (path, contents) = (
        directory.join("endpoint.env"),
        format!(
            "ALERA_AGENT_HOOK_PORT={port}\nALERA_AGENT_HOOK_TOKEN={token}\nALERA_AGENT_HOOK_VERSION=1\n"
        ),
    );
    std::fs::write(&path, contents)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
