#![cfg(unix)]

use alera_agent_transport::{JsonLineProcess, JsonTransport, ProcessConfig};
use serde_json::json;

async fn home_seen(config: ProcessConfig) -> serde_json::Value {
    let mut transport = JsonLineProcess::spawn(ProcessConfig {
        executable: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            r#"printf '{"home":"%s"}\n' "${HOME-unset}""#.into(),
        ],
        ..config
    })
    .await
    .unwrap();
    transport.recv().await.unwrap().unwrap()
}

#[tokio::test]
async fn removed_variables_are_not_inherited_unless_set_explicitly() {
    let removed = home_seen(ProcessConfig {
        env_remove: vec!["HOME".into()],
        ..ProcessConfig::default()
    })
    .await;
    assert_eq!(removed, json!({"home": "unset"}));

    let mut config = ProcessConfig {
        env_remove: vec!["HOME".into()],
        ..ProcessConfig::default()
    };
    config.env.insert("HOME".into(), "/explicit".into());
    assert_eq!(home_seen(config).await, json!({"home": "/explicit"}));
}
