#[test]
fn parses_assistant_usage_for_supported_open_code_providers() {
    let entry = parse_opencode_usage_entry(
        1_000,
        r#"{"role":"assistant","providerID":"opencode-go","cost":1.25}"#,
    )
    .expect("entry");
    assert_eq!(entry.provider, OPENCODE_GO_PROVIDER);
    assert_eq!(entry.cost, 1.25);
}

#[test]
fn ignores_user_messages_and_other_providers() {
    assert!(
        parse_opencode_usage_entry(
            1_000,
            r#"{"role":"user","providerID":"opencode-go","cost":1.25}"#,
        )
        .is_none()
    );
    assert!(
        parse_opencode_usage_entry(
            1_000,
            r#"{"role":"assistant","providerID":"anthropic","cost":1.25}"#,
        )
        .is_none()
    );
}

#[test]
fn parses_authoritative_go_usage_windows() {
    let windows = parse_opencode_go_usage(&json!({
        "usage": {
            "rolling": { "percent": 2, "resetsAt": "2026-08-12T20:56:23.133Z" },
            "weekly": { "percent": 0, "resetsAt": "2026-08-17T00:00:00.133Z" },
            "monthly": { "percent": 101, "resetsAt": "2026-09-07T15:23:19.133Z" }
        }
    }))
    .expect("usage windows");
    assert_eq!(windows.len(), 3);
    assert_eq!(windows[0].label, "5 Hour");
    assert_eq!(windows[0].used_percent, 2.0);
    assert_eq!(windows[2].used_percent, 100.0);
    assert!(windows[0].resets_at.is_some());
}

#[test]
fn parses_opencode_api_credentials_without_exposing_other_auth_types() {
    let auth = json!({
        "opencode-go": { "type": "api", "key": "go-secret" },
        "opencode": { "type": "oauth", "access": "oauth-secret" }
    });
    assert_eq!(
        parse_opencode_auth_key(&auth, OPENCODE_GO_PROVIDER).as_deref(),
        Some("go-secret")
    );
    assert!(parse_opencode_auth_key(&auth, OPENCODE_ZEN_PROVIDER).is_none());
}

#[test]
fn parses_current_session_message_usage_shape() {
    let entry = parse_session_message_usage_entry(
        1_000,
        r#"{"type":"assistant","model":{"providerID":"opencode","id":"gpt-5.5"},"cost":2.5}"#,
    )
    .expect("entry");
    assert_eq!(entry.provider, OPENCODE_ZEN_PROVIDER);
    assert_eq!(entry.cost, 2.5);
}

#[test]
fn prefers_current_opencode_path_and_keeps_platform_fallbacks() {
    let paths = opencode_data_dir_candidates(
        None,
        Some("xdg"),
        Some(std::path::Path::new("home")),
        Some(std::path::Path::new("platform")),
    );
    assert_eq!(
        paths,
        vec![
            PathBuf::from("xdg/opencode"),
            PathBuf::from("home/.local/share/opencode"),
            PathBuf::from("platform/opencode"),
        ]
    );
}

#[test]
fn explicit_data_directory_disables_fallback_search() {
    let paths = opencode_data_dir_candidates(
        Some(" custom "),
        Some("xdg"),
        Some(std::path::Path::new("home")),
        Some(std::path::Path::new("platform")),
    );
    assert_eq!(paths, vec![PathBuf::from("custom")]);
}

#[test]
fn duplicate_home_platform_paths_are_removed() {
    let paths = opencode_data_dir_candidates(
        None,
        None,
        Some(std::path::Path::new("home")),
        Some(std::path::Path::new("home/.local/share")),
    );
    assert_eq!(paths, vec![PathBuf::from("home/.local/share/opencode")]);
}

#[tokio::test]
async fn go_usage_falls_back_to_the_next_key_only_after_a_rejection() {
    let keys = ["replaced-key".to_string(), "imported-key".to_string()];
    for (status, requested) in [
        (200, vec!["replaced-key"]),
        (500, vec!["replaced-key"]),
        (401, vec!["replaced-key", "imported-key"]),
        (403, vec!["replaced-key", "imported-key"]),
    ] {
        let sent = std::cell::RefCell::new(Vec::new());
        let response = send_with_key_fallback(
            &keys,
            |key| {
                sent.borrow_mut().push(key.to_string());
                let answer = if key == "replaced-key" { status } else { 200 };
                async move { answer }
            },
            |status| matches!(status, 401 | 403),
        )
        .await;
        assert_eq!(sent.into_inner(), requested, "{status}");
        assert_eq!(
            response,
            Some(if requested.len() == 2 { 200 } else { status })
        );
    }
    assert_eq!(
        send_with_key_fallback(&[], |_| async { 200 }, |_| false).await,
        None
    );
}

#[test]
fn an_older_server_or_no_console_workspace_leaves_the_key_readers() {
    assert_eq!(
        opencode_server_limits(404, false, None),
        OpenCodeServerLimits::Unsupported
    );
    assert_eq!(
        opencode_server_limits(200, true, None),
        OpenCodeServerLimits::Unsupported
    );
    assert_eq!(
        opencode_server_limits(200, false, Some(&json!({"location":{"directory":"/"},"data":null}))),
        OpenCodeServerLimits::Unsupported
    );
}

#[test]
fn a_failed_server_read_keeps_opencode_s_reason() {
    assert_eq!(
        opencode_server_limits(401, false, Some(&json!({"message":" Console login expired "}))),
        OpenCodeServerLimits::Failed("Console login expired".into())
    );
    assert_eq!(
        opencode_server_limits(500, false, None),
        OpenCodeServerLimits::Failed(OPENCODE_SERVER_PROBE_FAILED.into())
    );
}

#[test]
fn a_zen_only_workspace_reports_no_limits() {
    let body = json!({"data":{"workspace":{"id":"wrk","usageURL":"https://opencode.ai"},"budgets":[]}});
    assert_eq!(
        opencode_server_limits(200, false, Some(&body)),
        OpenCodeServerLimits::Empty
    );
}

#[test]
fn server_limits_read_go_meters_and_console_budgets() {
    let meter = |percent: f64, limited: bool| {
        json!({"percent":percent,"limited":limited,"resetsAt":1_800_000_000_000_i64})
    };
    let body = json!({"data":{
        "workspace":{"id":"wrk","usageURL":"https://opencode.ai"},
        "go":{"rolling":meter(12.5, false),"weekly":meter(40.0, true),"monthly":meter(120.0, false)},
        "budgets":[
            {"id":"b1","limit":100,"spent":25,"scope":"combined","per":"set","coverage":"all",
             "models":[],"shared":false,"resetsAt":1_800_000_000_000_i64},
            {"id":"b2","limit":10,"spent":9,"scope":"each","per":"model","coverage":"models",
             "models":[{"providerID":"opencode","modelID":"a","name":"Model A","spent":5},
                       {"providerID":"opencode","modelID":"b","name":"Model B","spent":2}],
             "shared":false,"resetsAt":1_800_000_000_000_i64}
        ]
    }});
    let OpenCodeServerLimits::Windows(windows) = opencode_server_limits(200, false, Some(&body))
    else {
        panic!("expected windows");
    };
    let summary: Vec<(&str, f64, Option<i64>)> = windows
        .iter()
        .map(|window| (window.label.as_str(), window.used_percent, window.window_minutes))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("Go · Session", 12.5, Some(300)),
            ("Go · Weekly", 100.0, Some(10_080)),
            ("Go · Monthly", 100.0, None),
            ("Console · Shared · All spend", 25.0, None),
            ("Console · Individual · Model A", 50.0, None),
            ("Console · Individual · Model B", 20.0, None),
        ]
    );
    assert_eq!(windows[0].resets_at, Some(1_800_000_000_000));
}
