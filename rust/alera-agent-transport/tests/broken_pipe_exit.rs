#![cfg(unix)]

//! A child closes its stdin on its way out, so a write can fail before its
//! exit is visible. The fixtures hold that moment open on purpose.

use std::time::{Duration, Instant};

use alera_agent_transport::{JsonLineProcess, JsonTransport, ProcessConfig, TransportError};
use serde_json::json;
use tokio::sync::Mutex;

/// A child that another test is starting holds copies of every pipe until its
/// exec, and a write to a pipe with such a copy does not fail.
static ONE_AT_A_TIME: Mutex<()> = Mutex::const_new(());

/// Runs `script` with its stdin already closed and waits until it says so.
async fn child_without_stdin(script: &str) -> JsonLineProcess {
    let mut transport = JsonLineProcess::spawn(ProcessConfig {
        executable: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            format!("exec 0<&-; echo '{{\"pid\":'$$'}}'; {script}").into(),
        ],
        ..ProcessConfig::default()
    })
    .await
    .unwrap();
    let ready = transport.recv().await.unwrap().unwrap();
    assert!(ready["pid"].is_u64(), "{ready}");
    transport
}

fn assert_reported_exit(error: &TransportError) {
    assert!(
        matches!(
            error,
            TransportError::ProcessExited {
                code: Some(7),
                signal: None,
                stderr,
            } if stderr.contains("Error: invalid config")
        ),
        "{error:?}"
    );
}

#[tokio::test]
async fn a_write_that_meets_an_exiting_child_reports_its_code_and_error_line() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport =
        child_without_stdin("sleep 0.3; echo 'Error: invalid config' >&2; exit 7").await;

    let error = transport.send(json!({"id": 1})).await.unwrap_err();

    assert_reported_exit(&error);
    assert!(matches!(
        transport.send(json!({"id": 2})).await,
        Err(TransportError::Closed)
    ));
}

#[tokio::test]
async fn a_descendant_that_keeps_stderr_open_does_not_delay_the_exit_error() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport =
        child_without_stdin("sleep 30 & sleep 0.3; echo 'Error: invalid config' >&2; exit 7").await;

    let started = Instant::now();
    let error = transport.send(json!({"id": 1})).await.unwrap_err();

    assert_reported_exit(&error);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn a_cancelled_send_leaves_the_exit_reason_to_the_next_receive() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport =
        child_without_stdin("sleep 0.5; echo 'Error: invalid config' >&2; exit 7").await;

    let cancelled =
        tokio::time::timeout(Duration::from_millis(50), transport.send(json!({"id": 1}))).await;
    assert!(cancelled.is_err(), "{cancelled:?}");
    assert!(matches!(
        transport.send(json!({"id": 2})).await,
        Err(TransportError::Closed)
    ));

    assert_reported_exit(&transport.recv().await.unwrap_err());
    assert!(matches!(
        transport.recv().await,
        Err(TransportError::Closed)
    ));
}

#[tokio::test]
async fn a_child_that_only_closed_stdin_is_killed_without_a_claimed_exit() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport = child_without_stdin("echo 'still here' >&2; exec sleep 30").await;

    let started = Instant::now();
    let error = transport.send(json!({"id": 1})).await.unwrap_err();

    assert!(
        matches!(
            &error,
            TransportError::ProcessExited {
                code: None,
                signal: None,
                stderr,
            } if stderr.contains("still here")
        ),
        "{error:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn an_exit_that_is_already_visible_still_waits_for_the_error_line() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport =
        child_without_stdin("sleep 0.1; echo 'Error: invalid config' >&2; exit 7").await;
    // Blocks the only thread, so the child is gone and its stderr is unread.
    std::thread::sleep(Duration::from_millis(500));

    assert_reported_exit(&transport.send(json!({"id": 1})).await.unwrap_err());
}

#[tokio::test]
async fn closing_after_a_cancelled_send_does_not_wait_for_a_child_that_lives_on() {
    let _turn = ONE_AT_A_TIME.lock().await;
    let mut transport = child_without_stdin("exec sleep 30").await;
    let cancelled =
        tokio::time::timeout(Duration::from_millis(50), transport.send(json!({"id": 1}))).await;
    assert!(cancelled.is_err(), "{cancelled:?}");

    let started = Instant::now();
    transport.close().await.unwrap();

    assert!(started.elapsed() < ProcessConfig::default().shutdown_timeout);
}
