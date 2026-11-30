use alera_provider_antigravity::{
    AntigravityPermissionMode, AntigravityProviderConfig, ANTIGRAVITY_AUTH_METHOD, APP_DATA_DIR,
    FORCE_FILE_STORAGE_ENV, GEMINI_HOME_ENV,
};
use alera_provider_protocol::RuntimeMode;
use std::ffi::OsString;
use std::path::PathBuf;

#[test]
fn runtime_modes_map_to_native_permission_modes() {
    for (mode, native) in [
        (
            RuntimeMode::ApprovalRequired,
            AntigravityPermissionMode::Default,
        ),
        (RuntimeMode::Auto, AntigravityPermissionMode::Auto),
        (
            RuntimeMode::AutoAcceptEdits,
            AntigravityPermissionMode::Default,
        ),
        (RuntimeMode::FullAccess, AntigravityPermissionMode::Default),
    ] {
        assert_eq!(
            AntigravityPermissionMode::from_runtime_mode(mode).unwrap(),
            native
        );
    }
}

#[test]
fn conflicting_explicit_permission_mode_is_rejected() {
    let config = AntigravityProviderConfig {
        runtime_mode: RuntimeMode::ApprovalRequired,
        permission_mode: AntigravityPermissionMode::Auto,
        ..Default::default()
    };
    assert!(config.validate().is_err());
}

#[test]
fn agy_runs_acp_with_the_profile_and_its_app_data_folder() {
    let mut config = AntigravityProviderConfig {
        profile_dir: Some(PathBuf::from("/tmp/agy-profile")),
        ..Default::default()
    };
    assert_eq!(config.executable, PathBuf::from("agy"));
    assert_eq!(config.auth_method_id, ANTIGRAVITY_AUTH_METHOD);
    assert_eq!(
        config.spawn_args(),
        [
            "acp",
            "--gemini-dir",
            "/tmp/agy-profile",
            "--app-data-dir",
            APP_DATA_DIR
        ]
        .map(OsString::from)
    );
    assert_eq!(
        config.effective_env().get(&OsString::from(GEMINI_HOME_ENV)),
        Some(&OsString::from("/tmp/agy-profile"))
    );
    assert_eq!(
        config
            .effective_env()
            .get(&OsString::from(FORCE_FILE_STORAGE_ENV)),
        Some(&OsString::from("1"))
    );

    config.env.insert(
        OsString::from("ANTIGRAVITY_PROFILE_DIR"),
        OsString::from("custom"),
    );
    assert_eq!(
        config
            .effective_env()
            .get(&OsString::from("ANTIGRAVITY_PROFILE_DIR")),
        Some(&OsString::from("custom"))
    );
}

#[test]
fn configured_arguments_follow_the_acp_subcommand_or_replace_it() {
    let mut config = AntigravityProviderConfig {
        args: vec![OsString::from("--sandbox")],
        ..Default::default()
    };
    assert_eq!(
        config.spawn_args(),
        ["acp", "--app-data-dir", APP_DATA_DIR, "--sandbox"].map(OsString::from)
    );
    config.args = ["acp", "--gemini-dir", "/custom"]
        .map(OsString::from)
        .to_vec();
    assert_eq!(config.spawn_args(), config.args);
    // A 1.4 server keeps its own arguments; initialize then refuses it.
    config.executable = PathBuf::from("/opt/agy/agy_acp_server.par");
    config.args = vec![OsString::from("--flag")];
    assert_eq!(config.spawn_args(), [OsString::from("--flag")]);
}

#[tokio::test]
async fn a_missing_runtime_is_named_without_its_path() {
    let config = alera_provider_antigravity::AntigravityProviderConfig {
        executable: std::path::PathBuf::from("/nonexistent/alera-test/agy"),
        ..Default::default()
    };
    let Err(error) = alera_provider_antigravity::AntigravityProvider::spawn(config).await else {
        panic!("a missing runtime cannot start");
    };
    let message = error.to_string();
    assert!(message.contains(alera_provider_antigravity::MISSING_RUNTIME_MESSAGE));
    assert!(message.contains("not found"));
    assert!(!message.contains("/nonexistent"));
}

#[tokio::test]
async fn other_spawn_failures_keep_their_transport_error() {
    let config = alera_provider_antigravity::AntigravityProviderConfig {
        executable: std::env::temp_dir(),
        ..Default::default()
    };
    let Err(error) = alera_provider_antigravity::AntigravityProvider::spawn(config).await else {
        panic!("a directory cannot start");
    };
    assert!(
        matches!(
            error,
            alera_provider_antigravity::alera_provider_protocol::ProviderError::Transport(_)
        ),
        "{error:?}"
    );
}
