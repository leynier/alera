//! Runtime modes a provider offers that cannot run in the catalog's cwd, as
//! T3 Code's `runtimeModeLimits`. They depend on the cwd, so they are read
//! on every catalog answer instead of living in the shared cache.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::InstanceDirectory;

/// Adds `runtimeModeLimits` to every provider entry of [catalog]. Only
/// Claude reports any: Auto where Claude's settings set `disableAutoMode`.
pub(super) async fn with_runtime_mode_limits(
    mut catalog: Value,
    instances: &InstanceDirectory,
    cwd: Option<PathBuf>,
) -> Value {
    let Some(providers) = catalog.get_mut("providers").and_then(Value::as_array_mut) else {
        return catalog;
    };
    for entry in providers {
        let limits = if entry["provider"] == "claudeAgent" && offers_auto(entry) {
            let env = entry["providerInstanceId"]
                .as_str()
                .and_then(|id| instances.find(id))
                .map(|instance| instance.env)
                .unwrap_or_default();
            let cwd = cwd.clone();
            tokio::task::spawn_blocking(move || claude_limits(&env, cwd.as_deref()))
                .await
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        entry["runtimeModeLimits"] = Value::Array(limits);
    }
    catalog
}

fn offers_auto(entry: &Value) -> bool {
    entry["runtimeModes"]
        .as_array()
        .is_some_and(|modes| modes.iter().any(|mode| mode == "auto"))
}

fn claude_limits(
    env: &std::collections::BTreeMap<String, String>,
    cwd: Option<&Path>,
) -> Vec<Value> {
    alera_provider_claude::claude_auto_mode_limit(env, cwd)
        .map(|limit| json!({"mode": "auto", "reason": limit.as_str()}))
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn claude_settings_that_turn_auto_off_limit_auto() {
        let dir = std::env::temp_dir().join(format!("alera-mode-limits-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let env = BTreeMap::from([(
            "CLAUDE_CONFIG_DIR".to_owned(),
            dir.to_string_lossy().into_owned(),
        )]);
        assert!(claude_limits(&env, None).is_empty());
        std::fs::write(
            dir.join("settings.json"),
            r#"{"disableAutoMode":"disable"}"#,
        )
        .unwrap();
        assert_eq!(
            claude_limits(&env, None),
            vec![json!({"mode": "auto", "reason": "user-settings"})]
        );
        std::fs::remove_dir_all(dir).ok();
    }
}
