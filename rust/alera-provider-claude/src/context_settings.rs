//! The window Claude Code auto-compacts against, read the way the CLI reads
//! it, as T3 Code's `resolveAutoCompactWindow` (20841cdfb6, b54dad1032,
//! 5f95653f25). `--settings` beats the settings files, which go managed,
//! local, project, then user; a settings `env` beats the process env, and
//! `CLAUDE_CODE_AUTO_COMPACT_WINDOW` beats the `autoCompactWindow` keys.

use crate::skills::{parse_lenient_json, read_text, settings_paths, SkillEnvironment};
use claude_agent_sdk::ClaudeAgentOptions;
use serde_json::Value;

const WINDOW_ENV: &str = "CLAUDE_CODE_AUTO_COMPACT_WINDOW";
const MIN_WINDOW: u64 = 100_000;
const MAX_WINDOW: u64 = 1_000_000;

/// The auto-compact window for a CLI launched with [options], or `None`
/// when Claude Code uses its own or auto-compaction is off.
pub(crate) fn auto_compact_window(options: &ClaudeAgentOptions) -> Option<u64> {
    let environment = SkillEnvironment::new(options, options.cwd.as_deref());
    let mut layers = Vec::new();
    layers.extend(options.settings.as_deref().and_then(launch_settings));
    if let Some(config_dir) = environment.config_dir() {
        // `settings_paths` lists the files lowest precedence first.
        let mut files = settings_paths(&config_dir, &environment);
        files.reverse();
        layers.extend(
            files
                .iter()
                .filter_map(|path| parse_lenient_json(&read_text(path)?))
                .filter(Value::is_object),
        );
    }
    let model = options.model.as_deref().map(without_window_suffix);
    resolve(&layers, |key| environment.var(key), model)
}

/// `--settings` takes inline JSON or a file path.
fn launch_settings(value: &str) -> Option<Value> {
    let text = if value.trim_start().starts_with('{') {
        value.to_owned()
    } else {
        read_text(std::path::Path::new(value))?
    };
    parse_lenient_json(&text).filter(Value::is_object)
}

/// [layers] are settings objects, highest precedence first.
fn resolve(
    layers: &[Value],
    process_env: impl Fn(&str) -> Option<String>,
    model: Option<&str>,
) -> Option<u64> {
    let env = |name: &str| {
        layers
            .iter()
            .find_map(|layer| layer.get("env")?.get(name)?.as_str().map(str::to_owned))
            .or_else(|| process_env(name))
    };
    // With auto-compaction off Claude never compacts, so there is no point.
    if ["DISABLE_COMPACT", "DISABLE_AUTO_COMPACT"]
        .iter()
        .any(|name| env(name).as_deref().is_some_and(env_truthy))
    {
        return None;
    }
    let enabled = layers
        .iter()
        .find_map(|layer| layer.get("autoCompactEnabled")?.as_bool());
    if enabled == Some(false) {
        return None;
    }
    if let Some(window) = env(WINDOW_ENV).and_then(|value| valid_window(&Value::from(value))) {
        return Some(window);
    }
    layers
        .iter()
        .find_map(|layer| window_from(layer, model))
        .flatten()
}

/// `Some(None)` when the layer sets the model's window to `auto`.
fn window_from(settings: &Value, model: Option<&str>) -> Option<Option<u64>> {
    let model_window = model
        .and_then(|model| settings.get("modelSettings")?.get(model))
        .and_then(|setting| setting.get("autoCompactWindow"));
    if model_window.and_then(Value::as_str) == Some("auto") {
        return Some(None);
    }
    model_window
        .and_then(valid_window)
        .or_else(|| settings.get("autoCompactWindow").and_then(valid_window))
        .map(Some)
}

fn valid_window(value: &Value) -> Option<u64> {
    let window = match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }?;
    (MIN_WINDOW..=MAX_WINDOW)
        .contains(&window)
        .then_some(window)
}

/// Claude Code's `isEnvTruthy`.
fn env_truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn without_window_suffix(model: &str) -> &str {
    let lower = model.to_ascii_lowercase();
    if lower.ends_with("[1m]") {
        &model[..model.len() - 4]
    } else {
        model
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn no_env(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn the_env_window_wins_over_settings_and_settings_env_over_the_process() {
        let layers = [json!({"autoCompactWindow": 300_000})];
        assert_eq!(resolve(&layers, no_env, None), Some(300_000));
        let env = |key: &str| (key == WINDOW_ENV).then(|| "150000".to_owned());
        assert_eq!(resolve(&layers, env, None), Some(150_000));
        let layers = [
            json!({"env": {WINDOW_ENV: "200000"}}),
            json!({"autoCompactWindow": 300_000}),
        ];
        assert_eq!(resolve(&layers, env, None), Some(200_000));
        // Out of range is ignored.
        assert_eq!(
            resolve(&[json!({"autoCompactWindow": 50_000})], no_env, None),
            None
        );
    }

    #[test]
    fn a_model_setting_wins_and_auto_leaves_it_to_claude() {
        let layers = [
            json!({"modelSettings": {"claude-opus-5-5": {"autoCompactWindow": 400_000}},
                   "autoCompactWindow": 200_000}),
        ];
        assert_eq!(
            resolve(&layers, no_env, Some("claude-opus-5-5")),
            Some(400_000)
        );
        assert_eq!(resolve(&layers, no_env, Some("other")), Some(200_000));
        let auto = [
            json!({"modelSettings": {"m": {"autoCompactWindow": "auto"}}}),
            json!({"autoCompactWindow": 200_000}),
        ];
        assert_eq!(resolve(&auto, no_env, Some("m")), None);
        assert_eq!(
            without_window_suffix("claude-opus-5-5[1m]"),
            "claude-opus-5-5"
        );
    }

    #[test]
    fn compaction_turned_off_reports_no_window() {
        let layers = [json!({"autoCompactWindow": 200_000})];
        let off = |key: &str| (key == "DISABLE_AUTO_COMPACT").then(|| "yes".to_owned());
        assert_eq!(resolve(&layers, off, None), None);
        let disabled = [json!({"autoCompactEnabled": false}), layers[0].clone()];
        assert_eq!(resolve(&disabled, no_env, None), None);
        let not_truthy = |key: &str| (key == "DISABLE_COMPACT").then(|| "0".to_owned());
        assert_eq!(resolve(&layers, not_truthy, None), Some(200_000));
    }

    #[test]
    fn launch_and_file_settings_are_read() {
        let dir = std::env::temp_dir().join(format!(
            "alera-claude-compact-{}-{}",
            std::process::id(),
            line!()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            r#"{"autoCompactWindow": 250000}"#,
        )
        .unwrap();
        let mut options = ClaudeAgentOptions::default();
        options.env.insert(
            "CLAUDE_CONFIG_DIR".into(),
            dir.to_string_lossy().into_owned(),
        );
        options.env.insert(WINDOW_ENV.into(), String::new());
        assert_eq!(auto_compact_window(&options), Some(250_000));
        options.settings = Some(r#"{"autoCompactWindow": 120000}"#.into());
        assert_eq!(auto_compact_window(&options), Some(120_000));
        std::fs::remove_dir_all(dir).ok();
    }
}
