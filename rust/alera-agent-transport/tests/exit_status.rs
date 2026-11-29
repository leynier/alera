use alera_agent_transport::{JsonLineProcess, JsonTransport, ProcessConfig, TransportError};

#[cfg(unix)]
#[tokio::test]
async fn a_killed_process_names_its_signal() {
    let mut transport = JsonLineProcess::spawn(ProcessConfig {
        executable: "/bin/sh".into(),
        args: vec!["-c".into(), "kill -KILL $$".into()],
        ..ProcessConfig::default()
    })
    .await
    .unwrap();

    let error = transport.recv().await.unwrap_err();
    assert!(
        matches!(
            error,
            TransportError::ProcessExited {
                code: None,
                signal: Some(9),
                ..
            }
        ),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("after signal 9 (SIGKILL)"),
        "{error}"
    );
}

#[test]
fn a_refused_file_access_explains_eperm_without_quoting_more() {
    let error = TransportError::ProcessExited {
        code: Some(1),
        signal: None,
        stderr: String::new(),
    };
    assert_eq!(
        error.to_string(),
        "provider process exited with exit code 1"
    );

    let error = TransportError::ProcessExited {
        code: Some(1),
        signal: None,
        stderr: "Error: Operation not permitted (os error 1)".into(),
    };
    let message = error.to_string();
    assert!(
        message.contains("denied access to a file or folder (EPERM)"),
        "{message}"
    );
    assert!(message.contains("Files and Folders"), "{message}");

    let error = TransportError::ProcessExited {
        code: None,
        signal: None,
        stderr: "spawn EPERM".into(),
    };
    assert!(error.to_string().contains("(EPERM)"));

    let error = TransportError::ProcessExited {
        code: None,
        signal: None,
        stderr: "KEEPERMISSIONS".into(),
    };
    assert!(!error.to_string().contains("(EPERM)"));
}
