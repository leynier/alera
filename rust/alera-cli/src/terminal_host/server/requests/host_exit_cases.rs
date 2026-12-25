use std::collections::HashMap;
use std::time::Duration;

use crate::terminal_host::client::ClientHandle;
use crate::terminal_host::server::actor_test_harness::{local_client, mobile_client, test_actor};
use crate::terminal_host::server::{ClientState, ServerCommand};
use crate::terminal_host::ServerInbox;

/// The caller hangs up as soon as it has read the response, so its connection
/// can already be gone when the actor queues the exit behind that response.
async fn accepted_exit_after_hang_up(
    client: fn(ClientHandle) -> ClientState,
    request_type: &str,
) -> ServerCommand {
    let dir = tempfile::tempdir().unwrap();
    let (handle, receiver) = ClientHandle::test_channels();
    drop(receiver);
    let mut actor = test_actor(&dir, HashMap::from([(1, client(handle))]), HashMap::new()).await;
    let (inbox, mut commands) = ServerInbox::channel();
    actor.inbox = inbox;

    let request = serde_json::json!({"id": 1, "type": request_type, "payload": {"force": true}});
    actor.handle_line(1, request.to_string()).await;

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match commands.recv().await.unwrap() {
                ServerCommand::ClientDisconnected { .. } => {}
                command => return command,
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{request_type} was accepted and then forgotten"))
}

#[tokio::test]
async fn an_accepted_restart_survives_a_client_that_already_hung_up() {
    let clients: [fn(ClientHandle) -> ClientState; 2] =
        [local_client, |handle| mobile_client(handle, "phone")];
    for client in clients {
        assert!(matches!(
            accepted_exit_after_hang_up(client, "host.restart").await,
            ServerCommand::RequestedRestart
        ));
    }
}

#[tokio::test]
async fn an_accepted_shutdown_survives_a_client_that_already_hung_up() {
    assert!(matches!(
        accepted_exit_after_hang_up(local_client, "host.shutdown").await,
        ServerCommand::RequestedShutdown
    ));
}
