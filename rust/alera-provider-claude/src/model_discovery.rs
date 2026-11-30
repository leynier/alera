//! The models Claude Code reports when it initializes, as T3 Code's
//! `claudeReportedModels`. The CLI starts without a prompt, so no request
//! reaches the API, and its list brings new models (Fable 5.2 and later)
//! without a manifest.

use crate::skills::{managed_settings_path, SkillEnvironment};
use claude_agent_sdk::{ClaudeAgentOptions, ClaudeClient};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::time::Duration;

const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const MAX_MODELS: usize = 200;
const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Starts Claude Code with [options], reads the models `initialize`
/// reports and stops it. Hooks, filesystem and claude.ai MCP servers and IDE
/// discovery are off, so a status check does not run them.
pub async fn discover_claude_models(mut options: ClaudeAgentOptions) -> Result<Vec<Value>, String> {
    probe_options(&mut options);
    let client = tokio::time::timeout(PROBE_TIMEOUT, ClaudeClient::connect(options))
        .await
        .map_err(|_| "Claude Code did not start in time.".to_owned())?
        .map_err(|_| "Claude Code could not start.".to_owned())?;
    let info = client.server_info();
    let _ = client.close().await;
    Ok(info
        .as_ref()
        .map(claude_reported_models)
        .unwrap_or_default())
}

fn probe_options(options: &mut ClaudeAgentOptions) {
    let environment = SkillEnvironment::new(options, options.cwd.as_deref());
    // A managed MCP file already excludes filesystem servers and forbids the flag.
    let managed_mcp = managed_settings_path(&environment)
        .and_then(|path| path.parent().map(|parent| parent.join("managed-mcp.json")))
        .is_some_and(|path| path.exists());
    options.mcp_servers.clear();
    options.strict_mcp_config = !managed_mcp;
    options.allowed_tools.clear();
    options.settings = Some(r#"{"disableAllHooks":true}"#.into());
    options.permission_mode = None;
    options.resume = None;
    options.initialize_timeout = PROBE_TIMEOUT;
    options
        .extra_args
        .insert("no-session-persistence".into(), None);
    for (key, value) in [
        ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
        ("CLAUDE_CODE_AUTO_CONNECT_IDE", "0"),
        ("CLAUDE_CODE_IDE_SKIP_AUTO_INSTALL", "1"),
    ] {
        options.env.insert(key.into(), value.into());
    }
}

/// The catalog entries for the `models` of an `initialize` answer: the id
/// Claude Code takes, its display name and the effort levels it supports.
/// `default` is Claude Code's pointer at its own default model, not a model,
/// and a model listed twice (by alias and by resolved id) is listed once.
pub fn claude_reported_models(server_info: &Value) -> Vec<Value> {
    let mut known = HashSet::new();
    let mut models = Vec::new();
    for info in server_info
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .take(MAX_MODELS)
    {
        let Some(id) = info
            .get("value")
            .or_else(|| info.get("id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty() && *id != "default")
        else {
            continue;
        };
        let ids = [Some(id), info.get("resolvedModel").and_then(Value::as_str)]
            .into_iter()
            .flatten()
            .map(comparable_id)
            .filter(|id| !id.is_empty())
            .collect::<Vec<_>>();
        if ids.iter().any(|id| known.contains(id)) {
            continue;
        }
        known.extend(ids);
        let label = info
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(id);
        let mut model = json!({"id": id, "label": label, "source": "discovered"});
        let efforts = supported_efforts(info);
        if !efforts.is_empty() {
            model["reasoningEfforts"] = json!(efforts);
        }
        models.push(model);
    }
    models
}

fn supported_efforts(info: &Value) -> Vec<&str> {
    if info.get("supportsEffort").and_then(Value::as_bool) == Some(false) {
        return Vec::new();
    }
    info.get("supportedEffortLevels")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|effort| EFFORTS.contains(effort))
        .collect()
}

/// An id without its context window suffix (`[1m]`), lowercased.
fn comparable_id(id: &str) -> String {
    let id = id.trim();
    let id = match (id.rfind('['), id.ends_with(']')) {
        (Some(start), true) => &id[..start],
        _ => id,
    };
    id.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reported_models_skip_default_and_repeats_and_keep_efforts() {
        let info = json!({"models": [
            {"value": "default", "displayName": "Default (recommended)"},
            {"value": "claude-fable-5-2", "displayName": "Fable 5.2",
             "supportsEffort": true, "supportedEffortLevels": ["low", "high", "max", "turbo"]},
            {"value": "opus", "displayName": "Opus", "resolvedModel": "claude-opus-5-5"},
            {"value": "claude-opus-5-5[1m]", "displayName": "Opus 1M"},
            {"value": "haiku", "displayName": " ", "supportsEffort": false,
             "supportedEffortLevels": ["low"]},
            {"displayName": "no id"}
        ]});
        assert_eq!(
            claude_reported_models(&info),
            vec![
                json!({"id": "claude-fable-5-2", "label": "Fable 5.2", "source": "discovered",
                       "reasoningEfforts": ["low", "high", "max"]}),
                json!({"id": "opus", "label": "Opus", "source": "discovered"}),
                json!({"id": "haiku", "label": "haiku", "source": "discovered"}),
            ]
        );
        assert!(claude_reported_models(&json!({})).is_empty());
    }

    #[test]
    fn the_probe_runs_without_hooks_mcp_servers_or_a_saved_session() {
        let mut options = ClaudeAgentOptions {
            permission_mode: Some("bypassPermissions".into()),
            resume: Some("session".into()),
            ..Default::default()
        };
        options
            .mcp_servers
            .insert("alera".into(), json!({"type": "stdio"}));
        probe_options(&mut options);
        assert!(options.mcp_servers.is_empty());
        assert_eq!(options.permission_mode, None);
        assert_eq!(options.resume, None);
        assert!(options.extra_args.contains_key("no-session-persistence"));
        assert_eq!(options.env["ENABLE_CLAUDEAI_MCP_SERVERS"], "false");
        assert!(options
            .settings
            .as_deref()
            .unwrap()
            .contains("disableAllHooks"));
    }
}
