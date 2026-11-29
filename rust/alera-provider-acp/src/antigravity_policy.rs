//! Antigravity's permission policy on the `agy acp` 1.5 CLI, after T3 Code's
//! `antigravitySessionMode` and `antigravityPermissionDisposition`
//! (`4099e62767`, `5dd565d6b1`). The CLI rejects the 1.4 `yolo` and
//! `auto_edit` modes, so those sessions stay in `default`, where agy asks and
//! Alera answers from the session's runtime mode. Auto uses agy's own `auto`
//! review when the session lists it, and otherwise asks as Supervised does.

use crate::runtime_response::{acp_error, permission_response};
use crate::transport::PendingRequest;
use crate::AcpProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{ApprovalDecision, ProviderError, RequestKind, RuntimeMode};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};

/// The native mode a session of `mode` runs in.
pub(crate) fn antigravity_session_mode(mode: RuntimeMode, offers_auto: bool) -> &'static str {
    match mode {
        RuntimeMode::Auto if offers_auto => "auto",
        _ => "default",
    }
}

/// Whether Alera answers a permission request itself instead of asking.
pub(crate) fn auto_approves(mode: RuntimeMode, cwd: Option<&Path>, tool_call: &Value) -> bool {
    let kind = tool_call
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("other");
    match mode {
        RuntimeMode::FullAccess => true,
        RuntimeMode::AutoAcceptEdits => {
            // Auto-accept covers reads and file changes in the thread's own
            // folder; the user decides the rest.
            matches!(kind, "read" | "search" | "think")
                || (matches!(kind, "edit" | "delete" | "move")
                    && changes_stay_in(cwd, &changed_paths(tool_call)))
        }
        // agy's Auto already reviewed what it sends, and Supervised asks.
        RuntimeMode::Auto | RuntimeMode::ApprovalRequired => false,
    }
}

/// Every path a tool call changes, as the agent sent it, or `None` when part
/// of the change names no path Alera can check.
fn changed_paths(tool_call: &Value) -> Option<Vec<String>> {
    let mut paths = Vec::new();
    let mut push = |value: Option<&Value>| -> Option<()> {
        let path = value?.as_str().filter(|path| checkable(path))?;
        paths.push(path.to_owned());
        Some(())
    };
    match tool_call.get("locations") {
        None | Some(Value::Null) => {}
        Some(Value::Array(locations)) => {
            for location in locations {
                push(location.get("path"))?;
            }
        }
        Some(_) => return None,
    }
    match tool_call.get("content") {
        None | Some(Value::Null) => {}
        Some(Value::Array(content)) => {
            for entry in content {
                match entry.get("type").and_then(Value::as_str) {
                    Some("content" | "terminal") => {}
                    Some("diff") => push(entry.get("path"))?,
                    _ => return None,
                }
            }
        }
        Some(_) => return None,
    }
    if let Some(input) = tool_call.get("rawInput").and_then(Value::as_object) {
        for key in ["path", "filePath", "file_path"] {
            if let Some(value) = input.get(key).filter(|value| !value.is_null()) {
                push(Some(value))?;
            }
        }
    }
    Some(paths)
}

/// A path that means the same file to the agent as joined to the folder.
fn checkable(path: &str) -> bool {
    if path.trim().is_empty() || path.contains('\0') {
        return false;
    }
    if Path::new(path).is_absolute() {
        return true;
    }
    let scheme = path
        .split_once(':')
        .is_some_and(|(prefix, _)| prefix.chars().all(|c| c.is_ascii_alphanumeric()));
    !(path.starts_with('~') || scheme || (cfg!(unix) && path.contains('\\')))
}

fn changes_stay_in(cwd: Option<&Path>, paths: &Option<Vec<String>>) -> bool {
    let (Some(cwd), Some(paths)) = (cwd, paths) else {
        return false;
    };
    let Some(root) = canonical(cwd) else {
        return false;
    };
    !paths.is_empty()
        && paths
            .iter()
            .all(|path| canonical(&cwd.join(path)).is_some_and(|path| path.starts_with(&root)))
}

/// The path with its existing ancestors' links resolved, so a new file is
/// checked where it will land. Fails closed on anything it cannot read.
fn canonical(path: &Path) -> Option<PathBuf> {
    let mut candidate = path.to_path_buf();
    let mut missing = Vec::new();
    loop {
        match std::fs::canonicalize(&candidate) {
            Ok(real) => {
                let mut real = real;
                for part in missing.iter().rev() {
                    real.push(part);
                }
                return Some(real);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        if std::fs::symlink_metadata(&candidate).is_ok() {
            return None; // A dangling link.
        }
        match candidate.components().next_back() {
            Some(Component::Normal(name)) => missing.push(name.to_owned()),
            _ => return None,
        }
        if !candidate.pop() {
            return None;
        }
    }
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Answers an Antigravity permission request the session's runtime mode
    /// already grants. Returns whether it did.
    pub(crate) async fn answer_from_policy(
        &mut self,
        pending: &PendingRequest,
    ) -> Result<bool, ProviderError> {
        if self.config.flavor != crate::AcpFlavor::Antigravity
            || pending.method != "session/request_permission"
            || pending.kind == RequestKind::ToolUserInput
        {
            return Ok(false);
        }
        let Some((mode, cwd)) = self.session_policy.clone() else {
            return Ok(false);
        };
        let tool_call = pending.params.get("toolCall").unwrap_or(&Value::Null);
        if !auto_approves(mode, cwd.as_deref(), tool_call) {
            return Ok(false);
        }
        let Ok(wire) = permission_response(&pending.params, ApprovalDecision::Accept) else {
            return Ok(false); // No allow option: the user decides.
        };
        self.client
            .respond(&pending.rpc_id, Ok(wire))
            .await
            .map_err(acp_error)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sessions_stay_in_default_unless_auto_is_listed() {
        assert_eq!(
            antigravity_session_mode(RuntimeMode::FullAccess, true),
            "default"
        );
        assert_eq!(
            antigravity_session_mode(RuntimeMode::AutoAcceptEdits, true),
            "default"
        );
        assert_eq!(antigravity_session_mode(RuntimeMode::Auto, true), "auto");
        assert_eq!(
            antigravity_session_mode(RuntimeMode::Auto, false),
            "default"
        );
    }

    #[test]
    fn auto_accept_edits_covers_only_changes_in_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let cwd = Some(folder.path());
        let inside = json!({"kind":"edit","locations":[{"path":"src/new.rs"}]});
        let absolute = json!({"kind":"edit","content":[{"type":"diff",
            "path": folder.path().join("a.txt").to_str().unwrap()}]});
        let outside = json!({"kind":"edit","locations":[{"path":"../escape.rs"}]});
        let unknown = json!({"kind":"edit","content":[{"type":"other"}]});
        let pathless = json!({"kind":"edit"});
        let command = json!({"kind":"execute","rawInput":{"CommandLine":"rm -rf /"}});
        let mode = RuntimeMode::AutoAcceptEdits;
        assert!(auto_approves(mode, cwd, &inside));
        assert!(auto_approves(mode, cwd, &absolute));
        assert!(auto_approves(mode, cwd, &json!({"kind":"read"})));
        assert!(!auto_approves(mode, cwd, &outside));
        assert!(!auto_approves(mode, cwd, &unknown));
        assert!(!auto_approves(mode, cwd, &pathless));
        assert!(!auto_approves(mode, cwd, &command));
        assert!(!auto_approves(mode, None, &inside));
        assert!(!auto_approves(
            mode,
            cwd,
            &json!({"kind":"edit","locations":[{"path":"~/x"}]})
        ));
    }

    #[test]
    fn full_access_allows_and_supervised_and_auto_ask() {
        let command = json!({"kind":"execute"});
        assert!(auto_approves(RuntimeMode::FullAccess, None, &command));
        assert!(!auto_approves(RuntimeMode::Auto, None, &command));
        assert!(!auto_approves(
            RuntimeMode::ApprovalRequired,
            None,
            &json!({"kind":"read"})
        ));
    }
}
