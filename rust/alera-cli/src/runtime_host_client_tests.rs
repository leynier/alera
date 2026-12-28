use super::*;
use crate::terminal_host::protocol::{
    RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
    RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
};
use crate::terminal_host::runtime_owner::RuntimeOwnerGuard;

fn control(capabilities: &[&str]) -> RuntimeHostControl {
    RuntimeHostControl {
        protocol_version: PROTOCOL_VERSION,
        port: 1234,
        token: "token".to_string(),
        runtime_capabilities: capabilities.iter().map(|value| value.to_string()).collect(),
    }
}

#[test]
fn required_capability_must_be_advertised() {
    let base = [
        RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    ];
    assert!(control(&base).is_usable(None));
    assert!(!control(&base).is_usable(Some(RUNTIME_HOST_ORCHESTRATION_CAPABILITY)));
    assert!(!control(&base).is_usable(Some(RUNTIME_HOST_MOBILE_CAPABILITY)));

    let with_orchestration = [
        RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
    ];
    assert!(control(&with_orchestration).is_usable(Some(RUNTIME_HOST_ORCHESTRATION_CAPABILITY)));
    assert!(!control(&with_orchestration).is_usable(Some(
        RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY
    )));

    let with_terminal_inspection = [
        RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
    ];
    assert!(control(&with_terminal_inspection).is_usable(Some(
        RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY
    )));

    let with_mobile = [
        RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
        RUNTIME_HOST_MOBILE_CAPABILITY,
    ];
    assert!(control(&with_mobile).is_usable(Some(RUNTIME_HOST_MOBILE_CAPABILITY)));
}

#[test]
fn cli_hello_identifies_the_cli_client() {
    let payload = control_hello_payload(&control(&[
        RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    ]))
    .unwrap();

    assert_eq!(payload["clientKind"], json!("cli"));
    assert_eq!(payload["supportedTabKinds"], json!(["agentChat"]));
    assert_eq!(payload["capabilities"], json!(["agentChatV1"]));
}

#[test]
fn chat_hello_carries_the_trimmed_private_credential() {
    let payload = control_hello_payload_with_credential(&control(&[]), Some("chat-secret"));

    assert_eq!(payload["clientKind"], json!("chat-mcp"));
    assert_eq!(payload["chatCredential"], json!("chat-secret"));
    assert_eq!(payload["supportedTabKinds"], json!([]));
    assert_eq!(payload["capabilities"], json!([]));
}

#[test]
fn chat_credential_files_are_trimmed_and_empty_files_are_rejected() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("chat.token");
    std::fs::write(&path, "  chat-secret\n").unwrap();
    assert_eq!(read_chat_credential(&path).unwrap(), "chat-secret");

    std::fs::write(&path, " \n").unwrap();
    assert!(read_chat_credential(&path).is_err());
}

#[tokio::test]
async fn live_host_missing_required_capability_requires_restart() {
    let (port, server) = start_hello_server().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(CONTROL_FILE_NAME),
        serde_json::to_string(&json!({
            "protocolVersion": PROTOCOL_VERSION,
            "port": port,
            "token": "token",
            "runtimeCapabilities": [
                RUNTIME_HOST_CAPABILITY,
                RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            ],
        }))
        .unwrap(),
    )
    .unwrap();

    let error = match RuntimeHostRpcClient::connect_with_required_capability(
        dir.path(),
        RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
    )
    .await
    {
        Ok(_) => panic!("expected a restart-required capability error"),
        Err(error) => error,
    };

    assert!(error.to_string().contains("Restart Alera"));
    server.await.unwrap();
}

#[tokio::test]
async fn live_host_missing_baseline_capability_requires_restart_for_orchestration() {
    let (port, server) = start_hello_server().await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join(CONTROL_FILE_NAME),
        serde_json::to_string(&json!({
            "protocolVersion": PROTOCOL_VERSION,
            "port": port,
            "token": "token",
            "runtimeCapabilities": [
                RUNTIME_HOST_CAPABILITY,
                RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
            ],
        }))
        .unwrap(),
    )
    .unwrap();

    let error = match RuntimeHostRpcClient::connect_with_required_capability(
        dir.path(),
        RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
    )
    .await
    {
        Ok(_) => panic!("expected a restart-required capability error"),
        Err(error) => error,
    };

    assert!(error.to_string().contains("Restart Alera"));
    server.await.unwrap();
}

async fn start_hello_server() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let (read_half, mut write_half) = socket.into_split();
        let mut lines = BufReader::new(read_half).lines();
        let line = lines.next_line().await.unwrap().unwrap();
        let request: Value = serde_json::from_str(&line).unwrap();
        let response = json!({
            "id": request["id"],
            "ok": true,
            "payload": {},
        });
        let mut bytes = serde_json::to_vec(&response).unwrap();
        bytes.push(b'\n');
        write_half.write_all(&bytes).await.unwrap();
    });
    (port, server)
}

#[test]
fn a_host_answer_reads_without_the_wire_format_exception_prefix() {
    let raw = "FormatException: Workspace id is required.";
    let answer = RuntimeHostAnswer(raw.to_string());
    assert_eq!(answer.to_string(), "Workspace id is required.");
    assert_eq!(answer.0, raw, "the wire text itself is kept");

    let chained = anyhow::Error::new(RuntimeHostAnswer(raw.to_string())).context("Could not start");
    assert_eq!(
        format!("{chained:#}"),
        "Could not start: Workspace id is required."
    );

    let state = RuntimeHostAnswer("A runtime mutation is in progress.".to_string());
    assert_eq!(state.to_string(), "A runtime mutation is in progress.");
}

const REFUSED: &str = "Refusing to start a duplicate host";

fn write_control(runtime_dir: &Path, port: u16) {
    write_control_of(runtime_dir, port, PROTOCOL_VERSION, std::process::id());
}

fn write_control_of(runtime_dir: &Path, port: u16, protocol_version: i64, pid: u32) {
    std::fs::write(
        runtime_dir.join(RUNTIME_CONTROL_FILE_NAME),
        serde_json::to_vec(&json!({
            "protocolVersion": protocol_version,
            "pid": pid,
            "port": port,
            "token": "token",
            "runtimeCapabilities": [
                RUNTIME_HOST_CAPABILITY,
                RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            ],
        }))
        .unwrap(),
    )
    .unwrap();
}

/// This process stands in for the live host that owns the directory.
fn owned_directory() -> (tempfile::TempDir, RuntimeOwnerGuard) {
    let dir = tempfile::tempdir().unwrap();
    let owner = RuntimeOwnerGuard::acquire(dir.path()).unwrap();
    (dir, owner)
}

/// The server answers on the same single thread as the waiting client, so
/// this also fails when the wait blocks that thread.
#[tokio::test]
async fn a_live_owner_is_reached_once_its_control_file_appears() {
    let (dir, _owner) = owned_directory();
    let (port, server) = start_hello_server().await;

    let (client, ()) = tokio::join!(
        RuntimeHostRpcClient::connect_to_live_owner(dir.path(), None),
        async {
            sleep(Duration::from_millis(200)).await;
            write_control(dir.path(), port);
        }
    );

    assert!(client.unwrap().is_some());
    server.await.unwrap();
}

#[tokio::test]
async fn a_live_owner_that_never_becomes_usable_is_refused_at_the_limit() {
    let (dir, _owner) = owned_directory();
    let limit = Duration::from_millis(300);

    let started = Instant::now();
    let error = RuntimeHostRpcClient::connect_to_live_owner_within(dir.path(), None, limit)
        .await
        .err()
        .unwrap();

    assert!(error.to_string().contains(REFUSED), "{error}");
    assert!(started.elapsed() >= limit);
}

#[tokio::test]
async fn a_live_owner_that_never_answers_is_refused_before_the_request_timeout() {
    let (dir, _owner) = owned_directory();
    let silent = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap();
    write_control(dir.path(), silent.local_addr().unwrap().port());

    let started = Instant::now();
    let error = RuntimeHostRpcClient::connect_to_live_owner_within(
        dir.path(),
        None,
        Duration::from_millis(300),
    )
    .await
    .err()
    .unwrap();

    assert!(error.to_string().contains(REFUSED), "{error}");
    assert!(started.elapsed() < REQUEST_TIMEOUT);
}

#[tokio::test]
async fn a_recycled_process_id_is_not_waited_for() {
    let (dir, owner) = owned_directory();
    drop(owner);
    let record_path = dir.path().join("runtime-owner.json");
    let mut record: Value = serde_json::from_slice(&std::fs::read(&record_path).unwrap()).unwrap();
    let marker = record["processStartMarker"].as_u64().unwrap();
    record["processStartMarker"] = json!(marker + 1);
    std::fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();

    let connected = timeout(
        Duration::from_secs(10),
        RuntimeHostRpcClient::connect_to_live_owner_within(
            dir.path(),
            None,
            Duration::from_secs(60),
        ),
    )
    .await
    .expect("a process that is not the owner was waited for");

    assert!(connected.unwrap().is_none());
}

#[tokio::test]
async fn a_live_owner_of_another_protocol_version_is_refused_without_waiting() {
    for version in [PROTOCOL_VERSION - 1, PROTOCOL_VERSION + 1] {
        let (dir, _owner) = owned_directory();
        write_control_of(dir.path(), 1, version, std::process::id());

        let refused = timeout(
            Duration::from_secs(10),
            RuntimeHostRpcClient::connect_to_live_owner_within(
                dir.path(),
                None,
                Duration::from_secs(60),
            ),
        )
        .await
        .expect("an incompatible owner was waited for");

        let error = refused.err().unwrap();
        assert!(error.to_string().contains(REFUSED), "{error}");
    }
}

/// None of these says anything about the host that owns the directory now.
#[tokio::test]
async fn a_control_file_that_does_not_describe_the_owner_is_waited_out() {
    let (stale, empty, partial) = (
        |dir: &Path| write_control_of(dir, 1, PROTOCOL_VERSION - 1, u32::MAX),
        |dir: &Path| std::fs::write(dir.join(RUNTIME_CONTROL_FILE_NAME), "").unwrap(),
        |dir: &Path| {
            std::fs::write(
                dir.join(RUNTIME_CONTROL_FILE_NAME),
                "{\"protocolVersion\": 1, \"pid\"",
            )
            .unwrap()
        },
    );
    let leftovers: [&dyn Fn(&Path); 3] = [&stale, &empty, &partial];
    for leave in leftovers {
        let (dir, _owner) = owned_directory();
        leave(dir.path());
        let (port, server) = start_hello_server().await;

        let (client, ()) = tokio::join!(
            RuntimeHostRpcClient::connect_to_live_owner(dir.path(), None),
            async {
                sleep(Duration::from_millis(200)).await;
                write_control(dir.path(), port);
            }
        );

        assert!(client.unwrap().is_some());
        server.await.unwrap();
    }
}
