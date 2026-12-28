use std::path::Path;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use super::{RuntimeHostClosed, RuntimeHostRpcClient};

pub(super) async fn connect_or_start_persistent(
    runtime_dir: &Path,
) -> Result<RuntimeHostRpcClient> {
    let mut client = match RuntimeHostRpcClient::connect(runtime_dir).await? {
        Some(client) => client,
        None => RuntimeHostRpcClient::start(runtime_dir, None, true).await?,
    };
    let status = client.request_value("status.get", &json!({})).await?;
    if status
        .get("persistent")
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        return Ok(client);
    }
    let promoted = client
        .request_value("host.promotePersistent", &json!({}))
        .await?;
    if promoted
        .get("persistent")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return Err(anyhow!(
            "runtime host did not confirm persistent lifecycle mode"
        ));
    }
    Ok(client)
}

/// Looks a second time when the host stops while it answers: a stop that was
/// already under way must not fail the start after it. That repeats only a
/// status read and the promotion, which change nothing the second time.
pub(super) async fn start_persistent(runtime_dir: &Path) -> Result<Value> {
    match persistent_status(runtime_dir).await {
        Err(error) if host_went_away(&error) => persistent_status(runtime_dir).await,
        status => status,
    }
}

async fn persistent_status(runtime_dir: &Path) -> Result<Value> {
    let mut client = connect_or_start_persistent(runtime_dir).await?;
    client.request_value("status.get", &json!({})).await
}

fn host_went_away(error: &anyhow::Error) -> bool {
    use std::io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset};

    error.is::<RuntimeHostClosed>()
        || error.downcast_ref::<std::io::Error>().is_some_and(|error| {
            matches!(
                error.kind(),
                BrokenPipe | ConnectionAborted | ConnectionReset
            )
        })
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use super::*;
    use crate::terminal_host::protocol::{
        PROTOCOL_VERSION, RUNTIME_HOST_BOOTSTRAP_CAPABILITY, RUNTIME_HOST_CAPABILITY,
        RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    };

    #[tokio::test]
    async fn existing_host_is_promoted_over_the_same_connection() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = socket.into_split();
            let mut lines = BufReader::new(read_half).lines();
            let mut request_types = Vec::new();
            for payload in [
                json!({}),
                json!({"persistent": false}),
                json!({"persistent": true}),
            ] {
                let line = lines.next_line().await.unwrap().unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                request_types.push(request["type"].as_str().unwrap().to_string());
                let response = json!({
                    "id": request["id"],
                    "ok": true,
                    "payload": payload,
                });
                let mut bytes = serde_json::to_vec(&response).unwrap();
                bytes.push(b'\n');
                write_half.write_all(&bytes).await.unwrap();
            }
            request_types
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("host.json"),
            serde_json::to_vec(&json!({
                "protocolVersion": PROTOCOL_VERSION,
                "port": port,
                "token": "token",
                "persistent": false,
                "runtimeCapabilities": [
                    RUNTIME_HOST_CAPABILITY,
                    RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                    RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
                ],
            }))
            .unwrap(),
        )
        .unwrap();

        let client = connect_or_start_persistent(dir.path()).await.unwrap();
        drop(client);

        assert_eq!(
            server.await.unwrap(),
            ["hello", "status.get", "host.promotePersistent"]
        );
    }

    #[tokio::test]
    async fn already_persistent_host_does_not_need_the_new_promotion_verb() {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read_half, mut write_half) = socket.into_split();
            let mut lines = BufReader::new(read_half).lines();
            let mut request_types = Vec::new();
            for payload in [json!({}), json!({"persistent": true})] {
                let line = lines.next_line().await.unwrap().unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                request_types.push(request["type"].as_str().unwrap().to_string());
                let response = json!({
                    "id": request["id"],
                    "ok": true,
                    "payload": payload,
                });
                let mut bytes = serde_json::to_vec(&response).unwrap();
                bytes.push(b'\n');
                write_half.write_all(&bytes).await.unwrap();
            }
            request_types
        });
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("host.json"),
            serde_json::to_vec(&json!({
                "protocolVersion": PROTOCOL_VERSION,
                "port": port,
                "token": "token",
                "persistent": true,
                "runtimeCapabilities": [
                    RUNTIME_HOST_CAPABILITY,
                    RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                    RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
                ],
            }))
            .unwrap(),
        )
        .unwrap();

        let client = connect_or_start_persistent(dir.path()).await.unwrap();
        drop(client);

        assert_eq!(server.await.unwrap(), ["hello", "status.get"]);
    }

    /// A host that answers each connection with the next script and then hangs
    /// up. Returns the requests of each connection.
    async fn scripted_host(
        runtime_dir: &Path,
        scripts: Vec<Vec<Value>>,
    ) -> tokio::task::JoinHandle<Vec<Vec<String>>> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        std::fs::write(
            runtime_dir.join("host.json"),
            serde_json::to_vec(&json!({
                "protocolVersion": PROTOCOL_VERSION,
                "port": listener.local_addr().unwrap().port(),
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
        tokio::spawn(async move {
            let mut connections = Vec::new();
            for script in scripts {
                let (socket, _) =
                    tokio::time::timeout(std::time::Duration::from_secs(10), listener.accept())
                        .await
                        .expect("the client did not connect again")
                        .unwrap();
                let (read_half, mut write_half) = socket.into_split();
                let mut lines = BufReader::new(read_half).lines();
                let mut requests = Vec::new();
                for mut answer in script {
                    let line = lines.next_line().await.unwrap().unwrap();
                    let request: Value = serde_json::from_str(&line).unwrap();
                    requests.push(request["type"].as_str().unwrap().to_string());
                    answer["id"] = request["id"].clone();
                    write_half
                        .write_all(format!("{answer}\n").as_bytes())
                        .await
                        .unwrap();
                }
                connections.push(requests);
            }
            connections
        })
    }

    fn ok(payload: Value) -> Value {
        json!({"ok": true, "payload": payload})
    }

    #[tokio::test]
    async fn a_start_that_loses_a_stopping_host_looks_once_more() {
        let status = json!({"persistent": true});
        let dir = tempfile::tempdir().unwrap();
        let host = scripted_host(
            dir.path(),
            vec![
                vec![ok(json!({}))],
                vec![ok(json!({})), ok(status.clone()), ok(status.clone())],
            ],
        )
        .await;

        assert_eq!(start_persistent(dir.path()).await.unwrap(), status);
        assert_eq!(
            host.await.unwrap(),
            [vec!["hello"], vec!["hello", "status.get", "status.get"]]
        );
    }

    #[tokio::test]
    async fn a_start_gives_up_when_the_second_host_goes_away_too() {
        let dir = tempfile::tempdir().unwrap();
        let hello = || vec![ok(json!({}))];
        let host = scripted_host(dir.path(), vec![hello(), hello()]).await;

        let error = start_persistent(dir.path()).await.unwrap_err();

        assert!(host_went_away(&error), "{error:?}");
        assert_eq!(host.await.unwrap(), [["hello"], ["hello"]]);
    }

    #[tokio::test]
    async fn a_refused_start_is_not_repeated() {
        let dir = tempfile::tempdir().unwrap();
        let refusal = json!({"ok": false, "error": "not now"});
        let host = scripted_host(dir.path(), vec![vec![ok(json!({})), refusal]]).await;

        let error = start_persistent(dir.path()).await.unwrap_err();

        assert_eq!(error.to_string(), "not now");
        assert_eq!(host.await.unwrap(), [["hello", "status.get"]]);
    }
}
