//! The skills Antigravity's `skills.json` configs and plugins add, after T3
//! Code `1c379b63ba`, `d389f8b3ac` and the fixes around them. A config lists
//! `entries` (a folder or a `SKILL.md`) and `inherits` other configs, each
//! narrowed by `include_only` and `exclude` folder names; agy does not expand
//! `~`, so relative paths stay relative to the config's folder. A plugin in
//! `<profile>/config/plugins/<name>` adds its `skills/` folder and the paths
//! its first manifest lists, shown as `<plugin>:<skill>`.

use crate::skills::{budget_exhausted, present, Filter, Mode, Scan};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_CONFIG_BYTES: u64 = 1_000_000;
const MAX_INHERIT_DEPTH: usize = 10;
// agy reads only the first manifest present, and skips the plugin when
// that one does not parse.
const PLUGIN_MANIFESTS: &[&[&str]] = &[
    &[".antigravity-plugin", "plugin.json"],
    &[".gemini-plugin", "plugin.json"],
    &["plugin.json"],
];
// agy ignores `skills` in an Agent Plugins manifest.
const AGENT_PLUGINS_SCHEMA_PREFIX: &str = "https://agent-plugins.org/schemas/";

fn resolve(raw: &str, base: &Path) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        path.to_owned()
    } else {
        base.join(path)
    }
}

fn names(entry: &Value, key: &str) -> Vec<String> {
    entry
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

fn narrow(parent: &Filter, entry: &Value) -> Filter {
    let mut filter = parent.clone();
    let include = names(entry, "include_only");
    if !include.is_empty() {
        filter.include_groups.push(include);
    }
    filter.exclude.extend(names(entry, "exclude"));
    filter
}

impl Scan {
    /// A file's text within the scan budget, `None` when it is missing.
    fn read_small(&mut self, path: &Path) -> Result<Option<String>, String> {
        let Some(info) = present(fs::metadata(path), path)? else {
            return Ok(None);
        };
        if !info.is_file() {
            return Ok(None);
        }
        if info.len() > MAX_CONFIG_BYTES.min(self.remaining_bytes) {
            return Err(budget_exhausted(path));
        }
        let Some(bytes) = present(fs::read(path), path)? else {
            return Ok(None);
        };
        self.remaining_bytes = self.remaining_bytes.saturating_sub(bytes.len() as u64);
        let text = String::from_utf8_lossy(&bytes);
        Ok(Some(text.trim_start_matches('\u{feff}').to_owned()))
    }

    pub(crate) fn config(
        &mut self,
        path: &Path,
        base: &Path,
        scope: &str,
        filter: &Filter,
        visited: &[PathBuf],
        depth: usize,
    ) -> Result<(), String> {
        if depth > MAX_INHERIT_DEPTH || visited.iter().any(|seen| seen == path) {
            return Ok(());
        }
        let Some(raw) = self.read_small(path)? else {
            return Ok(());
        };
        let Ok(config) = serde_json::from_str::<Value>(&raw) else {
            return Ok(());
        };
        let mut visited = visited.to_vec();
        visited.push(path.to_owned());
        for inherited in config
            .get("inherits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(raw) = inherited.get("path").and_then(Value::as_str) else {
                continue;
            };
            let inherited_path = resolve(raw, base);
            let inherited_base = inherited_path.parent().unwrap_or(base).to_owned();
            let narrowed = narrow(filter, inherited);
            self.config(
                &inherited_path,
                &inherited_base,
                scope,
                &narrowed,
                &visited,
                depth + 1,
            )?;
        }
        for entry in config
            .get("entries")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(raw) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            self.directory(
                &resolve(raw, base),
                scope,
                Mode::Manifest,
                &narrow(filter, entry),
                None,
            )?;
        }
        Ok(())
    }

    /// The skill paths a plugin's manifest adds, or `None` when agy skips
    /// the plugin.
    fn plugin_skill_paths(&mut self, plugin: &Path) -> Result<Option<Vec<PathBuf>>, String> {
        for segments in PLUGIN_MANIFESTS {
            let path = segments
                .iter()
                .fold(plugin.to_path_buf(), |path, part| path.join(part));
            if !fs::metadata(&path).is_ok_and(|info| info.is_file()) {
                continue;
            }
            let Some(raw) = self.read_small(&path)? else {
                return Ok(None);
            };
            let Ok(manifest) = serde_json::from_str::<Value>(&raw) else {
                return Ok(None);
            };
            if manifest
                .get("$schema")
                .and_then(Value::as_str)
                .is_some_and(|schema| schema.starts_with(AGENT_PLUGINS_SCHEMA_PREFIX))
            {
                return Ok(Some(Vec::new()));
            }
            let entries = match manifest.get("skills") {
                Some(Value::String(entry)) => vec![entry.clone()],
                Some(Value::Array(entries)) => entries
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                None | Some(Value::Null) => Vec::new(),
                Some(_) => return Ok(None),
            };
            return Ok(Some(
                entries.iter().map(|entry| plugin.join(entry)).collect(),
            ));
        }
        Ok(None)
    }

    pub(crate) fn plugins(&mut self, profile: &Path) -> Result<(), String> {
        let plugins_dir = profile.join("config").join("plugins");
        let Some(entries) = present(fs::read_dir(&plugins_dir), &plugins_dir)? else {
            return Ok(());
        };
        let mut plugins: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        if plugins.is_empty() {
            return Ok(());
        }
        plugins.sort();
        let preferences = self
            .read_small(&profile.join("config").join("config.json"))?
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());
        let disabled = |name: &str| {
            preferences.as_ref().and_then(|preferences| {
                preferences.pointer(&format!(
                    "/plugins/{}/enabled",
                    name.replace('~', "~0").replace('/', "~1")
                ))
            }) == Some(&Value::Bool(false))
        };
        for name in plugins {
            let directory = plugins_dir.join(&name);
            if disabled(&name) || !fs::metadata(&directory).is_ok_and(|info| info.is_dir()) {
                continue;
            }
            let Some(paths) = self.plugin_skill_paths(&directory)? else {
                continue;
            };
            self.directory(
                &directory.join("skills"),
                "user",
                Mode::Directory,
                &Filter::default(),
                Some(&name),
            )?;
            for path in paths {
                self.directory(
                    &path,
                    "user",
                    Mode::Manifest,
                    &Filter::default(),
                    Some(&name),
                )?;
            }
        }
        Ok(())
    }
}
