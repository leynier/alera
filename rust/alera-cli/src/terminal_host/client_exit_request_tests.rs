use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncBufReadExt as _, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use super::*;
use crate::terminal_host::client::{connection_loop, ClientFrame, ClientHandle};
use crate::terminal_host::server::ServerInboxReceiver;

fn is_exit(command: &ServerCommand, kind: HostExitKind) -> bool {
    match kind {
        HostExitKind::Restart => matches!(command, ServerCommand::RequestedRestart),
        HostExitKind::Shutdown => matches!(command, ServerCommand::RequestedShutdown),
    }
}

/// Waits for the exit and returns how many other commands came before it.
async fn wait_for_exit(commands: &mut ServerInboxReceiver, kind: HostExitKind) -> usize {
    tokio::time::timeout(Duration::from_secs(10), async {
        let mut others = 0;
        loop {
            let command = commands.recv().await.expect("the inbox stays open");
            if is_exit(&command, kind) {
                return others;
            }
            others += 1;
        }
    })
    .await
    .expect("an accepted exit must reach the actor")
}

#[tokio::test]
async fn a_client_that_hangs_up_before_the_marker_is_written_still_exits_the_host() {
    for kind in [HostExitKind::Restart, HostExitKind::Shutdown] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (server, _) = listener.accept().await.unwrap();
        let (inbox, mut commands) = ServerInbox::channel();
        let (control, control_rx) = mpsc::unbounded_channel();
        let (terminal, terminal_rx) = mpsc::channel(4);
        let handle = ClientHandle::new(control, terminal);
        let connection = tokio::spawn(connection_loop(
            server,
            1,
            inbox.clone(),
            control_rx,
            terminal_rx,
        ));

        // The response is written and read before the marker is queued, which
        // is the window the actor leaves between the two.
        handle
            .send_control(json!({"id": 1, "ok": true}).into())
            .unwrap();
        let mut lines = BufReader::new(client).lines();
        assert!(lines.next_line().await.unwrap().is_some());
        drop(lines);
        connection.await.unwrap();

        let exit = HostExitRequest::after_response(inbox, kind);
        assert!(handle
            .send_control(ClientFrame::ExitRuntimeAfterWrite(exit))
            .is_err());

        wait_for_exit(&mut commands, kind).await;
    }
}

#[tokio::test]
async fn a_marker_left_in_a_closed_lane_still_exits_the_host() {
    let (inbox, mut commands) = ServerInbox::channel();
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, _terminal_rx) = mpsc::channel(4);
    let handle = ClientHandle::new(control, terminal);
    let exit = HostExitRequest::after_response(inbox, HostExitKind::Restart);
    handle
        .send_control(ClientFrame::ExitRuntimeAfterWrite(exit))
        .unwrap();

    drop(control_rx);

    assert_eq!(wait_for_exit(&mut commands, HostExitKind::Restart).await, 0);
}

#[tokio::test]
async fn the_response_is_written_before_the_exit_is_requested() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (server, _) = listener.accept().await.unwrap();
    let (inbox, mut commands) = ServerInbox::channel();
    let (control, control_rx) = mpsc::unbounded_channel();
    let (terminal, terminal_rx) = mpsc::channel(4);
    let handle = ClientHandle::new(control, terminal);
    handle
        .send_control(json!({"id": 1, "ok": true}).into())
        .unwrap();
    handle
        .send_control(ClientFrame::ExitRuntimeAfterWrite(
            HostExitRequest::after_response(inbox.clone(), HostExitKind::Restart),
        ))
        .unwrap();

    let connection = tokio::spawn(connection_loop(server, 1, inbox, control_rx, terminal_rx));
    assert_eq!(wait_for_exit(&mut commands, HostExitKind::Restart).await, 0);
    drop(handle);
    connection.await.unwrap();

    let mut lines = BufReader::new(client).lines();
    let response = lines.next_line().await.unwrap().unwrap();
    assert!(response.contains("\"ok\":true"));
}

#[tokio::test]
async fn a_client_that_never_reads_the_response_delays_the_exit_only_for_the_grace() {
    let (inbox, mut commands) = ServerInbox::channel();
    let started = std::time::Instant::now();
    // Held for the whole test, like a marker behind a blocked socket write.
    let _exit = HostExitRequest::after_response(inbox, HostExitKind::Shutdown);

    wait_for_exit(&mut commands, HostExitKind::Shutdown).await;

    assert!(started.elapsed() >= EXIT_RESPONSE_GRACE);
}

#[tokio::test]
async fn an_unconfirmed_relay_response_never_exits_the_host() {
    let (inbox, mut commands) = ServerInbox::channel();

    drop(HostExitRequest::after_receipt(inbox, HostExitKind::Restart));

    // An exit is requested synchronously on drop, so it would be waiting here.
    assert!(
        tokio::time::timeout(Duration::from_millis(50), commands.recv())
            .await
            .is_err()
    );
}
