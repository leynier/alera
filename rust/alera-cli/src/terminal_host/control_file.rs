use std::io::Write as _;
use std::path::{Path, PathBuf};

use chrono::{SecondsFormat, Utc};
use serde_json::json;

use alera_core::runtime::{
    create_private_runtime_file, prepare_private_runtime_directory, set_private_file_permissions,
};

use crate::terminal_host::agent_profile_capabilities::{
    RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_REMOVAL_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_SESSION_RESUME_CAPABILITY,
};
use crate::terminal_host::ai_assist_capabilities::{
    RUNTIME_HOST_AI_ASSIST_AGENT_TITLE_CAPABILITY, RUNTIME_HOST_AI_ASSIST_CHATGPT_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_CHATGPT_OPTIONS_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_OPENCODE_GO_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
    RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
};
use crate::terminal_host::ai_dictation_capabilities::RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY;
use crate::terminal_host::protocol::{
    PROTOCOL_VERSION, RUNTIME_HOST_ACCOUNT_CAPABILITY, RUNTIME_HOST_AGENT_PRESENCE_LINK_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILES_CAPABILITY, RUNTIME_HOST_AGENT_PROFILE_ORDERING_CAPABILITY,
    RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
    RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY, RUNTIME_HOST_AGENT_STATUS_CAPABILITY,
    RUNTIME_HOST_AUTOMATIONS_AUTHORING_CAPABILITY, RUNTIME_HOST_AUTOMATIONS_CAPABILITY,
    RUNTIME_HOST_AUTOMATION_TERMINAL_OBSERVE_CAPABILITY, RUNTIME_HOST_BINARY_FRAMES_CAPABILITY,
    RUNTIME_HOST_BOOTSTRAP_CAPABILITY, RUNTIME_HOST_CAPABILITY, RUNTIME_HOST_CLOUD_PUSH_CAPABILITY,
    RUNTIME_HOST_LIFECYCLE_CAPABILITY, RUNTIME_HOST_LINKED_ISSUES_CAPABILITY,
    RUNTIME_HOST_MANAGED_AGENT_PROFILES_CAPABILITY, RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
    RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY, RUNTIME_HOST_MOBILE_CAPABILITY,
    RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY, RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY,
    RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY, RUNTIME_HOST_MOBILE_NETBIRD_CAPABILITY,
    RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY,
    RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY,
    RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY, RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY,
    RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY,
    RUNTIME_HOST_ORCHESTRATION_ASSUME_AGENT_CAPABILITY, RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
    RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
    RUNTIME_HOST_ORCHESTRATION_WAIT_CAPABILITY, RUNTIME_HOST_PROJECT_HOSTS_CAPABILITY,
    RUNTIME_HOST_PULL_REQUEST_WATCH_CAPABILITY,
    RUNTIME_HOST_PULL_REQUEST_WATCH_EXECUTION_CAPABILITY, RUNTIME_HOST_RECIPES_CAPABILITY,
    RUNTIME_HOST_REMOTE_AGENT_HOOK_RELAY_CAPABILITY, RUNTIME_HOST_REMOTE_GIT_CAPABILITY,
    RUNTIME_HOST_REMOTE_HOST_LINK_CAPABILITY, RUNTIME_HOST_REMOTE_HOST_STATUS_CAPABILITY,
    RUNTIME_HOST_REMOTE_PROCESS_CAPABILITY, RUNTIME_HOST_REMOTE_RUNTIME_UPDATE_CAPABILITY,
    RUNTIME_HOST_REMOTE_SATELLITE_CAPABILITY, RUNTIME_HOST_REMOTE_SATELLITE_UNLINK_CAPABILITY,
    RUNTIME_HOST_REMOTE_SSH_WORKSPACES_CAPABILITY, RUNTIME_HOST_RESOURCE_MONITOR_CAPABILITY,
    RUNTIME_HOST_RESTART_CAPABILITY, RUNTIME_HOST_RUNS_CAPABILITY,
    RUNTIME_HOST_SSH_TARGET_IDENTITY_FILE_CAPABILITY,
    RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY, RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
    RUNTIME_HOST_TERMINAL_PULSE_CAPABILITY, RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
    RUNTIME_HOST_WORKSPACE_ARCHIVE_CAPABILITY, RUNTIME_HOST_WORKSPACE_FOCUS_CAPABILITY,
    RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY, RUNTIME_HOST_WORKSPACE_SLEEP_STATE_CAPABILITY,
};

/// Publishes the host's socket metadata to the control file the app reads.
///
/// The JSON is written to a sibling `<path>.tmp` and atomically renamed into
/// place so the app never observes a partially written file.
pub fn write_control_file(
    path: &Path,
    port: u16,
    token: &str,
    persistent: bool,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        prepare_private_runtime_directory(parent)?;
    }
    let mut body = json!({
        "protocolVersion": PROTOCOL_VERSION,
        "pid": std::process::id(),
        "port": port,
        "token": token,
        "runtimeCapabilities": [
            "agentChatV1",
            "chatOrchestrationV1",
            "workspaceDetailsV1",
            "gitOperationsProgressV1",
            super::protocol::RUNTIME_HOST_SAFE_HANDOFF_CAPABILITY,
            super::protocol::RUNTIME_HOST_SHARED_CHECKOUT_CAPABILITY,
            super::protocol::RUNTIME_HOST_REMOTE_AUTOMATION_CLEANUP_CAPABILITY,
            super::protocol::RUNTIME_HOST_OWNER_PRECHECK_CAPABILITY,
            super::protocol::RUNTIME_HOST_LINKED_OWNER_PRECHECK_CAPABILITY,
            "configurationSyncV1",
            RUNTIME_HOST_CAPABILITY,
            RUNTIME_HOST_ACCOUNT_CAPABILITY,
            RUNTIME_HOST_CLOUD_PUSH_CAPABILITY,
            RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
            RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
            RUNTIME_HOST_REMOTE_SSH_WORKSPACES_CAPABILITY,
            RUNTIME_HOST_REMOTE_HOST_LINK_CAPABILITY,
            RUNTIME_HOST_REMOTE_SATELLITE_CAPABILITY,
            RUNTIME_HOST_REMOTE_SATELLITE_UNLINK_CAPABILITY,
            RUNTIME_HOST_REMOTE_HOST_STATUS_CAPABILITY,
            RUNTIME_HOST_REMOTE_RUNTIME_UPDATE_CAPABILITY,
            RUNTIME_HOST_SSH_TARGET_IDENTITY_FILE_CAPABILITY,
            RUNTIME_HOST_REMOTE_GIT_CAPABILITY,
            RUNTIME_HOST_REMOTE_PROCESS_CAPABILITY,
            RUNTIME_HOST_REMOTE_AGENT_HOOK_RELAY_CAPABILITY,
            RUNTIME_HOST_PROJECT_HOSTS_CAPABILITY,
            RUNTIME_HOST_MOBILE_CAPABILITY,
            RUNTIME_HOST_MOBILE_NETBIRD_CAPABILITY,
            RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY,
            RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY,
            RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY,
            RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_PROMPT_WORKSPACE_SERVICE_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_RUNTIME_EVENTS_CAPABILITY,
            RUNTIME_HOST_WORKSPACE_ARCHIVE_CAPABILITY,
            RUNTIME_HOST_WORKSPACE_SLEEP_STATE_CAPABILITY,
            RUNTIME_HOST_WORKSPACE_FOCUS_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_WORKSPACE_WAKE_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_CHECKOUT_BUFFER_SAVE_CAPABILITY,
            RUNTIME_HOST_LINKED_ISSUES_CAPABILITY,
            RUNTIME_HOST_PULL_REQUEST_WATCH_CAPABILITY, RUNTIME_HOST_PULL_REQUEST_WATCH_EXECUTION_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_WATCH_EXECUTION_V2_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_FORGES_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_AGENT_DISPATCH_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_STACKS_CAPABILITY,
            RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY,
            RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY,
            RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY,
            RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY,
            RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY,
            RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY,
            RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILES_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILE_ORDERING_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILE_REMOVAL_CAPABILITY,
            RUNTIME_HOST_MANAGED_AGENT_PROFILES_CAPABILITY,
            RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
            RUNTIME_HOST_AI_ASSIST_AGENT_TITLE_CAPABILITY,
            RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
            RUNTIME_HOST_AI_ASSIST_OPENCODE_GO_CAPABILITY, RUNTIME_HOST_AI_ASSIST_CHATGPT_CAPABILITY,
            RUNTIME_HOST_AI_ASSIST_CHATGPT_OPTIONS_CAPABILITY,
            crate::terminal_host::ai_assist_capabilities::RUNTIME_HOST_AI_ASSIST_PULL_REQUEST_DETAILS_CAPABILITY,
            crate::terminal_host::ai_assist_capabilities::RUNTIME_HOST_AI_ASSIST_PULL_REQUEST_DETAILS_RESUME_CAPABILITY,
            RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY,
            RUNTIME_HOST_AGENT_PROFILE_SESSION_RESUME_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_ASSUME_AGENT_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
            RUNTIME_HOST_ORCHESTRATION_WAIT_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_INBOX_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_INBOX_ORIGIN_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_INBOX_DELIVERY_CAPABILITY,
            RUNTIME_HOST_RUNS_CAPABILITY,
            RUNTIME_HOST_RECIPES_CAPABILITY,
            RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY,
            RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
            RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
            RUNTIME_HOST_TERMINAL_PULSE_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_TERMINAL_HEADLESS_RESTART_CAPABILITY,
            RUNTIME_HOST_LIFECYCLE_CAPABILITY,
            RUNTIME_HOST_RESTART_CAPABILITY,
            RUNTIME_HOST_AGENT_STATUS_CAPABILITY,
            RUNTIME_HOST_AGENT_PRESENCE_LINK_CAPABILITY,
            RUNTIME_HOST_BINARY_FRAMES_CAPABILITY,
            RUNTIME_HOST_RESOURCE_MONITOR_CAPABILITY,
            RUNTIME_HOST_AUTOMATIONS_CAPABILITY,
            RUNTIME_HOST_AUTOMATIONS_AUTHORING_CAPABILITY,
            RUNTIME_HOST_AUTOMATION_TERMINAL_OBSERVE_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_AUTOMATION_REUSE_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_AUTOMATION_AGENT_CHAT_TARGET_CAPABILITY,
            crate::terminal_host::protocol::RUNTIME_HOST_VOICE_HOME_AGENT_CAPABILITY,
        ],
        "persistent": persistent,
        "startedAt": Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
    });
    super::agent_chat_capabilities::append_agent_chat_capabilities(&mut body);
    write_value(path, &body)
}

/// Promotes a live host's published lifecycle mode without changing its
/// identity, endpoint, token, capabilities, or start timestamp.
pub fn promote_persistent(path: &Path) -> std::io::Result<()> {
    let contents = std::fs::read_to_string(path)?;
    let mut body: serde_json::Value = serde_json::from_str(&contents)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    if body.get("persistent").and_then(serde_json::Value::as_bool) == Some(true) {
        return Ok(());
    }
    body["persistent"] = serde_json::Value::Bool(true);
    write_value(path, &body)
}

fn write_value(path: &Path, body: &serde_json::Value) -> std::io::Result<()> {
    let temp = temp_path(path);
    {
        let mut file = create_private_runtime_file(&temp)?;
        file.write_all(serde_json::to_string(&body)?.as_bytes())?;
        file.sync_all()?;
    }
    set_private_file_permissions(&temp)?;
    std::fs::rename(&temp, path)?;
    set_private_file_permissions(path)
}

/// Best-effort removal of the control file on shutdown; errors are swallowed.
pub fn delete_control_file(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn temp_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".tmp");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn assert_capabilities(actual: &Value, expected: Value) {
        let names = |value: &Value| -> std::collections::BTreeSet<String> {
            value
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| entry.as_str().unwrap().to_owned())
                .collect()
        };
        let mut expected = names(&expected);
        expected.extend(
            super::super::agent_chat_capabilities::AGENT_CHAT_EXPERIENCE_CAPABILITIES
                .iter()
                .map(|name| (*name).to_owned()),
        );
        assert_eq!(names(actual), expected);
        assert_eq!(actual.as_array().unwrap().len(), names(actual).len());
    }

    #[test]
    fn writes_and_reads_back_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("host.json");
        write_control_file(&path, 54321, "secret-token", true).unwrap();

        let contents = std::fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&contents).unwrap();
        assert_eq!(value["protocolVersion"], json!(PROTOCOL_VERSION));
        assert_eq!(value["port"], json!(54321));
        assert_eq!(value["token"], json!("secret-token"));
        assert_capabilities(
            &value["runtimeCapabilities"],
            json!([
                "agentChatV1",
    "agentChatDeferredStartV1",
    "agentChatUnselectedDraftV1",
    "agentChatPreferencesV1",
    "agentChatProviderSettingsV1",
    "agentChatEffortV1",
    "agentChatQueueSteerV1",
    "agentChatQueueEditV1",
    "agentChatQueueReorderV1",
    "agentChatForkV1",
    "agentChatRewindV1",
    "agentChatDeleteV1",
    "agentChatApprovalHistoryV1",
    "agentChatTurnDiffV1",
    "agentChatSkillsV1",
    "agentChatReadCursorV1",
    "agentChatGoalV1",
    "agentChatAcpChildSessionsV1",
    "agentChatWorkflowsV1",
    "agentChatGeneratedImagesV1",
    "agentChatViewedImagesV1",
    "agentChatTransfersV1",
    "agentChatForceStopV1",
    "agentChatTitleGenerationV1",
    "agentChatSecretRequestsV1",
    "chatOrchestrationPullRequestsV1",
    "chatOrchestrationSchedulesV1",
                "chatOrchestrationV1",
                "workspaceDetailsV1",
                "gitOperationsProgressV1",
                super::super::protocol::RUNTIME_HOST_SAFE_HANDOFF_CAPABILITY,
                super::super::protocol::RUNTIME_HOST_SHARED_CHECKOUT_CAPABILITY,
                super::super::protocol::RUNTIME_HOST_REMOTE_AUTOMATION_CLEANUP_CAPABILITY,
                super::super::protocol::RUNTIME_HOST_OWNER_PRECHECK_CAPABILITY,
                super::super::protocol::RUNTIME_HOST_LINKED_OWNER_PRECHECK_CAPABILITY,
                "configurationSyncV1",
                RUNTIME_HOST_CAPABILITY,
                RUNTIME_HOST_ACCOUNT_CAPABILITY,
                RUNTIME_HOST_CLOUD_PUSH_CAPABILITY,
                RUNTIME_HOST_BOOTSTRAP_CAPABILITY,
                RUNTIME_HOST_MANAGED_WORKSPACE_CAPABILITY,
                RUNTIME_HOST_REMOTE_SSH_WORKSPACES_CAPABILITY,
                RUNTIME_HOST_REMOTE_HOST_LINK_CAPABILITY,
                RUNTIME_HOST_REMOTE_SATELLITE_CAPABILITY,
                RUNTIME_HOST_REMOTE_SATELLITE_UNLINK_CAPABILITY,
                RUNTIME_HOST_REMOTE_HOST_STATUS_CAPABILITY,
                RUNTIME_HOST_REMOTE_RUNTIME_UPDATE_CAPABILITY,
                RUNTIME_HOST_SSH_TARGET_IDENTITY_FILE_CAPABILITY,
                RUNTIME_HOST_REMOTE_GIT_CAPABILITY,
                RUNTIME_HOST_REMOTE_PROCESS_CAPABILITY,
                RUNTIME_HOST_REMOTE_AGENT_HOOK_RELAY_CAPABILITY,
                RUNTIME_HOST_PROJECT_HOSTS_CAPABILITY,
                RUNTIME_HOST_MOBILE_CAPABILITY,
                RUNTIME_HOST_MOBILE_NETBIRD_CAPABILITY,
                RUNTIME_HOST_MOBILE_CLOUD_ENROLLMENT_CAPABILITY,
                RUNTIME_HOST_MOBILE_MUTATIONS_CAPABILITY,
                RUNTIME_HOST_MOBILE_PROJECT_MANAGEMENT_CAPABILITY,
                RUNTIME_HOST_WORKSPACE_SECTIONS_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_PROMPT_WORKSPACE_SERVICE_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_RUNTIME_EVENTS_CAPABILITY,
                RUNTIME_HOST_WORKSPACE_ARCHIVE_CAPABILITY,
                RUNTIME_HOST_WORKSPACE_SLEEP_STATE_CAPABILITY,
                RUNTIME_HOST_WORKSPACE_FOCUS_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_WORKSPACE_WAKE_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_CHECKOUT_BUFFER_SAVE_CAPABILITY,
                RUNTIME_HOST_LINKED_ISSUES_CAPABILITY,
                RUNTIME_HOST_PULL_REQUEST_WATCH_CAPABILITY,
                RUNTIME_HOST_PULL_REQUEST_WATCH_EXECUTION_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_WATCH_EXECUTION_V2_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_FORGES_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_AGENT_DISPATCH_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_PULL_REQUEST_STACKS_CAPABILITY,
                RUNTIME_HOST_MOBILE_SIDEBAR_PARITY_CAPABILITY,
                RUNTIME_HOST_MOBILE_TAB_RENAME_CAPABILITY,
                RUNTIME_HOST_MOBILE_TERMINAL_TITLES_CAPABILITY,
                RUNTIME_HOST_MOBILE_PORTABLE_SETTINGS_CAPABILITY,
                RUNTIME_HOST_MOBILE_AGENT_QUOTA_CAPABILITY,
                RUNTIME_HOST_AGENT_QUOTA_CLAUDE_TUI_CAPABILITY,
                RUNTIME_HOST_MOBILE_HOST_TOOLS_CAPABILITY,
                RUNTIME_HOST_ORCHESTRATION_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILES_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILE_ORDERING_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILE_REMOVAL_CAPABILITY,
                RUNTIME_HOST_MANAGED_AGENT_PROFILES_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_WORKSPACE_IDENTITY_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_AGENT_TITLE_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_SPEECH_MESSAGE_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_OPENCODE_GO_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_CHATGPT_CAPABILITY,
                RUNTIME_HOST_AI_ASSIST_CHATGPT_OPTIONS_CAPABILITY,
                crate::terminal_host::ai_assist_capabilities::RUNTIME_HOST_AI_ASSIST_PULL_REQUEST_DETAILS_CAPABILITY,
                crate::terminal_host::ai_assist_capabilities::RUNTIME_HOST_AI_ASSIST_PULL_REQUEST_DETAILS_RESUME_CAPABILITY,
                RUNTIME_HOST_REMOTE_AI_DICTATION_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILE_PROMPT_LAUNCH_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILE_LAUNCH_IDEMPOTENCY_CAPABILITY,
                RUNTIME_HOST_AGENT_PROFILE_SESSION_RESUME_CAPABILITY,
                RUNTIME_HOST_ORCHESTRATION_ASSUME_AGENT_CAPABILITY,
                RUNTIME_HOST_ORCHESTRATION_TERMINAL_INSPECTION_CAPABILITY,
                RUNTIME_HOST_ORCHESTRATION_WAIT_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_INBOX_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_INBOX_ORIGIN_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_INBOX_DELIVERY_CAPABILITY,
                RUNTIME_HOST_RUNS_CAPABILITY,
                RUNTIME_HOST_RECIPES_CAPABILITY,
                RUNTIME_HOST_TERMINAL_DEFERRED_INPUT_CAPABILITY,
                RUNTIME_HOST_TERMINAL_DRIVER_CAPABILITY,
                RUNTIME_HOST_TERMINAL_RESTART_CAPABILITY,
                RUNTIME_HOST_TERMINAL_PULSE_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_TERMINAL_HEADLESS_RESTART_CAPABILITY,
                RUNTIME_HOST_LIFECYCLE_CAPABILITY,
                RUNTIME_HOST_RESTART_CAPABILITY,
                RUNTIME_HOST_AGENT_STATUS_CAPABILITY,
                RUNTIME_HOST_AGENT_PRESENCE_LINK_CAPABILITY,
                RUNTIME_HOST_BINARY_FRAMES_CAPABILITY,
                RUNTIME_HOST_RESOURCE_MONITOR_CAPABILITY,
                RUNTIME_HOST_AUTOMATIONS_CAPABILITY,
                RUNTIME_HOST_AUTOMATIONS_AUTHORING_CAPABILITY,
                RUNTIME_HOST_AUTOMATION_TERMINAL_OBSERVE_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_AUTOMATION_REUSE_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_AUTOMATION_AGENT_CHAT_TARGET_CAPABILITY,
                crate::terminal_host::protocol::RUNTIME_HOST_VOICE_HOME_AGENT_CAPABILITY,
            ])
        );
        assert_eq!(value["persistent"], json!(true));
        assert_eq!(value["pid"], json!(std::process::id()));
        assert!(value["startedAt"].as_str().unwrap().ends_with('Z'));

        // The temp file must not linger after an atomic rename.
        assert!(!temp_path(&path).exists());
    }

    #[test]
    fn delete_is_best_effort() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("host.json");
        // Deleting a missing file must not panic.
        delete_control_file(&path);
        write_control_file(&path, 1, "t", false).unwrap();
        delete_control_file(&path);
        assert!(!path.exists());
    }

    #[test]
    fn promotion_preserves_control_identity_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("host.json");
        write_control_file(&path, 54321, "secret-token", false).unwrap();
        let before: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();

        promote_persistent(&path).unwrap();
        let promoted = std::fs::read_to_string(&path).unwrap();
        let after: Value = serde_json::from_str(&promoted).unwrap();
        assert_eq!(after["persistent"], json!(true));
        for key in ["pid", "port", "token", "startedAt", "runtimeCapabilities"] {
            assert_eq!(after[key], before[key], "{key} changed during promotion");
        }

        promote_persistent(&path).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), promoted);
    }

    #[cfg(unix)]
    #[test]
    fn control_file_is_private() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runtime").join("host.json");
        write_control_file(&path, 1, "secret", false).unwrap();

        assert_eq!(
            std::fs::metadata(path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
}
