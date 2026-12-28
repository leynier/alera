use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use alera_core::child_process::detached_windowless_async_command;
use anyhow::{anyhow, Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout, Instant};

mod owner_wait;
mod persistence;

use crate::terminal_host::protocol::{
    DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS, DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS,
    DEFAULT_SCROLLBACK_BYTES, PROTOCOL_VERSION, RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
    RUNTIME_HOST_CAPABILITY, RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CAPABILITY,
};

const CONTROL_FILE_NAME: &str = "host.json";
const RUNTIME_CONTROL_FILE_NAME: &str = "runtime-host.json";
const CONNECT_TIMEOUT: Duration = Duration::from_millis(750);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) struct RuntimeHostRpcClient {
    reader: Lines<BufReader<OwnedReadHalf>>,
    writer: OwnedWriteHalf,
    next_request_id: i64,
    shared_checkout_workspaces: bool,
}

#[derive(Debug, Deserialize)]
struct RuntimeHostControl {
    #[serde(rename = "protocolVersion")]
    protocol_version: i64,
    port: u16,
    token: String,
    #[serde(rename = "runtimeCapabilities", default)]
    runtime_capabilities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RuntimeHostFrame {
    id: Option<i64>,
    ok: Option<bool>,
    payload: Option<Value>,
    error: Option<String>,
    event: Option<String>,
}

impl RuntimeHostRpcClient {
    pub(crate) fn into_terminal_transport(
        self,
    ) -> (Lines<BufReader<OwnedReadHalf>>, OwnedWriteHalf, i64) {
        (self.reader, self.writer, self.next_request_id)
    }
    pub(crate) async fn connect(runtime_dir: &Path) -> Result<Option<Self>> {
        Self::connect_with_capability(runtime_dir, None).await
    }

    pub(crate) async fn connect_mobile(runtime_dir: &Path) -> Result<Option<Self>> {
        Self::connect_with_required_capability(runtime_dir, RUNTIME_HOST_MOBILE_CAPABILITY).await
    }

    pub(crate) async fn connect_with_required_capability(
        runtime_dir: &Path,
        required_capability: &str,
    ) -> Result<Option<Self>> {
        Self::connect_with_capability(runtime_dir, Some(required_capability)).await
    }

    async fn connect_with_capability(
        runtime_dir: &Path,
        required_capability: Option<&str>,
    ) -> Result<Option<Self>> {
        for control_path in [
            runtime_dir.join(CONTROL_FILE_NAME),
            runtime_dir.join(RUNTIME_CONTROL_FILE_NAME),
        ] {
            if let Some(client) =
                Self::connect_control_file(&control_path, required_capability).await?
            {
                return Ok(Some(client));
            }
        }
        Ok(None)
    }

    pub(crate) async fn connect_or_start(runtime_dir: &Path) -> Result<Self> {
        if let Some(client) = Self::connect(runtime_dir).await? {
            return Ok(client);
        }
        Self::start(runtime_dir, None, false).await
    }

    pub(crate) async fn connect_or_start_persistent(runtime_dir: &Path) -> Result<Self> {
        persistence::connect_or_start_persistent(runtime_dir).await
    }

    /// Makes sure that a persistent host runs and returns its status.
    pub(crate) async fn start_persistent(runtime_dir: &Path) -> Result<Value> {
        persistence::start_persistent(runtime_dir).await
    }

    pub(crate) async fn connect_or_start_mobile(runtime_dir: &Path) -> Result<Self> {
        Self::connect_or_start_with_required_capability(runtime_dir, RUNTIME_HOST_MOBILE_CAPABILITY)
            .await
    }

    pub(crate) async fn connect_or_start_with_required_capability(
        runtime_dir: &Path,
        required_capability: &str,
    ) -> Result<Self> {
        let chat_credential_path = std::env::var_os(crate::mcp_tools::CHAT_CREDENTIAL_FILE_ENV);
        if let Some(path) = chat_credential_path.as_ref() {
            read_chat_credential(Path::new(path))?;
        }
        if let Some(client) =
            Self::connect_with_required_capability(runtime_dir, required_capability).await?
        {
            return Ok(client);
        }
        if chat_credential_path.is_some() {
            return Err(anyhow!(
                "the chat-bound runtime host is unavailable; refusing an unbound connection"
            ));
        }
        Self::start(runtime_dir, Some(required_capability), false).await
    }

    async fn start(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        persistent: bool,
    ) -> Result<Self> {
        tokio::fs::create_dir_all(runtime_dir).await?;
        if let Some(client) = Self::connect_to_live_owner(runtime_dir, required_capability).await? {
            return Ok(client);
        }
        let control_file = runtime_dir.join(RUNTIME_CONTROL_FILE_NAME);
        let executable = std::env::current_exe().context("failed to resolve current alera CLI")?;
        let mut command = detached_windowless_async_command(executable);
        command
            .arg("runtime-host")
            .arg("--runtime-dir")
            .arg(runtime_dir)
            .arg("--control-file")
            .arg(&control_file)
            .arg("--empty-shutdown-delay-seconds")
            .arg(DEFAULT_EMPTY_SHUTDOWN_DELAY_SECONDS.to_string())
            .arg("--detached-session-shutdown-delay-seconds")
            .arg(DEFAULT_DETACHED_SESSION_SHUTDOWN_DELAY_SECONDS.to_string())
            .arg("--scrollback-bytes")
            .arg(DEFAULT_SCROLLBACK_BYTES.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // A host started by an MCP tool call outlives that call, and its
            // terminals must not claim the call's origin.
            .env_remove(crate::mcp_tools::ORIGIN_VARIABLE)
            .env_remove(crate::mcp_tools::CHAT_CREDENTIAL_FILE_ENV);
        if persistent {
            command.arg("--persistent");
        }
        command
            .spawn()
            .context("failed to start alera runtime-host")?;

        let deadline = Instant::now() + STARTUP_TIMEOUT;
        while Instant::now() < deadline {
            // Another client's host may have won the directory meanwhile, and
            // the desktop app names its control file differently.
            if let Some(client) =
                Self::connect_with_capability(runtime_dir, required_capability).await?
            {
                return Ok(client);
            }
            sleep(Duration::from_millis(100)).await;
        }
        Err(anyhow!("timed out waiting for alera runtime-host to start"))
    }

    async fn connect_control_file(
        control_path: &Path,
        required_capability: Option<&str>,
    ) -> Result<Option<Self>> {
        let contents = match tokio::fs::read_to_string(control_path).await {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("failed reading runtime host control file"),
        };
        let control: RuntimeHostControl = match serde_json::from_str(&contents) {
            Ok(control) => control,
            Err(_) => return Ok(None),
        };
        if !control.is_protocol_compatible() {
            return Ok(None);
        }
        if required_capability.is_none() && !control.is_usable(None) {
            return Ok(None);
        }

        let Some(client) = Self::connect_control(&control).await? else {
            return Ok(None);
        };
        if !control.is_usable(required_capability) {
            let required = required_capability.unwrap_or("requested");
            return Err(anyhow::Error::new(RuntimeHostAnswer(format!(
                "A live Alera runtime host does not support {required}. Restart Alera and retry."
            ))));
        }

        Ok(Some(client))
    }

    async fn connect_control(control: &RuntimeHostControl) -> Result<Option<Self>> {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), control.port);
        let stream = match timeout(CONNECT_TIMEOUT, TcpStream::connect(address)).await {
            Ok(Ok(stream)) => stream,
            Ok(Err(_)) | Err(_) => return Ok(None),
        };
        let (read_half, write_half) = stream.into_split();
        let mut client = RuntimeHostRpcClient {
            reader: BufReader::new(read_half).lines(),
            writer: write_half,
            next_request_id: 1,
            shared_checkout_workspaces: control.runtime_capabilities.iter().any(|capability| {
                capability
                    == crate::terminal_host::protocol::RUNTIME_HOST_SHARED_CHECKOUT_CAPABILITY
            }),
        };
        let hello = control_hello_payload(control)?;
        match timeout(REQUEST_TIMEOUT, client.request_value("hello", &hello)).await {
            Ok(Ok(_)) => Ok(Some(client)),
            Ok(Err(_)) | Err(_) => Ok(None),
        }
    }

    pub(crate) async fn request<T, P>(&mut self, request_type: &str, payload: &P) -> Result<T>
    where
        T: DeserializeOwned,
        P: Serialize + ?Sized,
    {
        let value = self.request_value(request_type, payload).await?;
        serde_json::from_value(value)
            .with_context(|| format!("runtime host response for {request_type} was invalid"))
    }

    /// Like `request_value` but bounded by a client-side deadline. Used by
    /// wait-capable orchestration verbs so a vanished host cannot hang the
    /// CLI past the server-side wait timeout.
    pub(crate) async fn request_value_with_deadline<P>(
        &mut self,
        request_type: &str,
        payload: &P,
        deadline_ms: u64,
    ) -> Result<Value>
    where
        P: Serialize + ?Sized,
    {
        match timeout(
            Duration::from_millis(deadline_ms),
            self.request_value(request_type, payload),
        )
        .await
        {
            Ok(result) => result,
            Err(_) => Err(anyhow!(
                "runtime host did not answer {request_type} within {deadline_ms}ms"
            )),
        }
    }

    pub(crate) async fn request_value<P>(
        &mut self,
        request_type: &str,
        payload: &P,
    ) -> Result<Value>
    where
        P: Serialize + ?Sized,
    {
        if crate::terminal_host::server::shared_checkout_compatibility::requires_shared_checkout_support(request_type) && !self.shared_checkout_workspaces {
            return Err(anyhow!("Update the Alera runtime before using {request_type}. Existing terminal sessions remain available."));
        }
        let id = self.next_request_id;
        self.next_request_id += 1;
        let mut line = serde_json::to_vec(&json!({
            "id": id,
            "type": request_type,
            "payload": payload,
        }))?;
        line.push(b'\n');
        self.writer.write_all(&line).await?;
        self.writer.flush().await?;

        loop {
            let Some(line) = self.reader.next_line().await? else {
                return Err(anyhow::Error::new(RuntimeHostClosed));
            };
            let frame: RuntimeHostFrame = serde_json::from_str(&line)?;
            if frame.event.is_some() {
                continue;
            }
            if frame.id != Some(id) {
                continue;
            }
            if frame.ok == Some(true) {
                return Ok(frame.payload.unwrap_or(Value::Null));
            }
            return Err(anyhow::Error::new(RuntimeHostAnswer(
                frame
                    .error
                    .unwrap_or_else(|| "runtime host request failed".to_string()),
            )));
        }
    }
}

/// A definitive answer from a live host: it refused the request or lacks a
/// capability. Retrying cannot change it, unlike a lost or starting host.
#[derive(Debug)]
pub(crate) struct RuntimeHostAnswer(pub(crate) String);

impl RuntimeHostAnswer {
    /// The answer as a person should read it. The wire renders a malformed
    /// request like Dart's `FormatException`, which is noise in a terminal.
    pub(crate) fn message(&self) -> &str {
        self.0.strip_prefix("FormatException: ").unwrap_or(&self.0)
    }
}

impl std::fmt::Display for RuntimeHostAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for RuntimeHostAnswer {}

/// The host went away before it answered. It may have carried out the request
/// already, so only a request that changes nothing twice may be repeated.
#[derive(Debug)]
struct RuntimeHostClosed;

impl std::fmt::Display for RuntimeHostClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("runtime host closed the connection")
    }
}

impl std::error::Error for RuntimeHostClosed {}

impl RuntimeHostControl {
    fn is_protocol_compatible(&self) -> bool {
        self.protocol_version == PROTOCOL_VERSION && !self.token.is_empty()
    }

    fn is_usable(&self, required_capability: Option<&str>) -> bool {
        self.is_protocol_compatible()
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_CAPABILITY)
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_BOOTSTRAP_CAPABILITY)
            && self
                .runtime_capabilities
                .iter()
                .any(|capability| capability == RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY)
            && match required_capability {
                None => true,
                Some(required) => self
                    .runtime_capabilities
                    .iter()
                    .any(|capability| capability == required),
            }
    }
}

fn read_chat_credential(path: &Path) -> Result<String> {
    let value = std::fs::read_to_string(path)
        .with_context(|| format!("could not read chat credential file {}", path.display()))?;
    let value = value.trim();
    if value.is_empty() {
        return Err(anyhow!("chat credential file is empty"));
    }
    Ok(value.to_owned())
}

fn chat_credential_from_environment() -> Result<Option<String>> {
    std::env::var_os(crate::mcp_tools::CHAT_CREDENTIAL_FILE_ENV)
        .map(|path| read_chat_credential(Path::new(&path)))
        .transpose()
}

fn control_hello_payload(control: &RuntimeHostControl) -> Result<Value> {
    let credential = chat_credential_from_environment()?;
    Ok(control_hello_payload_with_credential(
        control,
        credential.as_deref(),
    ))
}

fn control_hello_payload_with_credential(
    control: &RuntimeHostControl,
    credential: Option<&str>,
) -> Value {
    let mut payload = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "token": control.token,
        "clientKind": credential.map_or("cli", |_| "chat-mcp"),
        "sharedCheckoutWorkspacesV1": true,
        "supportedTabKinds": if credential.is_some() { Vec::<&str>::new() } else { vec!["agentChat"] },
        "capabilities": if credential.is_some() { Vec::<&str>::new() } else { vec!["agentChatV1"] },
    });
    if let Some(credential) = credential {
        payload["chatCredential"] = json!(credential);
    }
    payload
}

#[cfg(test)]
#[path = "runtime_host_client_tests.rs"]
mod tests;
