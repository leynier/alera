//! Plugins Claude Code loads inline, without installing them: `--plugin-dir`
//! launch arguments, then `CLAUDE_CODE_PLUGIN_DIRS` (T3 Code 5a15495de4,
//! a1b9e1cc87). The settings `env` value beats the inherited one.

use super::discovery::SkillRoot;
use super::environment::SkillEnvironment;
use super::lenient_json::parse_lenient_json;
use super::paths::{exists, read_text, resolve};
use super::plugins::{install_skill_roots, plugin_name_key, read_manifest};
use super::settings::{managed_settings_path, SkillSettings};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const PLUGIN_DIRS_ENV: &str = "CLAUDE_CODE_PLUGIN_DIRS";

/// The inline plugins' skill roots and the plugin names they claim, which
/// installed plugins of the same name then give up.
pub(crate) fn inline_plugin_skill_roots(
    config_dir: &Path,
    environment: &SkillEnvironment,
    settings: &SkillSettings,
) -> (Vec<SkillRoot>, HashSet<String>) {
    let cwd = environment.cwd();
    // Claude resolves a relative --plugin-dir against its cwd and expands no `~` in it.
    let launch = environment
        .plugin_dirs()
        .iter()
        .filter(|directory| {
            !directory.is_empty() && (cwd.is_some() || Path::new(directory).is_absolute())
        })
        .map(|directory| resolve(cwd, Path::new(directory)))
        .collect::<Vec<_>>();
    // Claude skips relative CLAUDE_CODE_PLUGIN_DIRS entries rather than resolving them.
    let separator = if cfg!(windows) { ';' } else { ':' };
    let listed = plugin_dirs_value(config_dir, environment).unwrap_or_default();
    let from_env = listed
        .split(separator)
        .map(|entry| environment.expand_home(entry.trim()))
        .filter(|directory| !directory.as_os_str().is_empty() && directory.is_absolute())
        .map(|directory| resolve(None, &directory));
    let mut roots = Vec::new();
    let mut names = HashSet::new();
    let mut seen = HashSet::new();
    for directory in launch.into_iter().chain(from_env) {
        for install_path in expand_plugin_directory(&directory) {
            if !seen.insert(install_path.clone()) {
                continue;
            }
            let manifest = read_manifest(&install_path);
            let prefix = manifest
                .as_ref()
                .and_then(|manifest| manifest.name.clone())
                .or_else(|| {
                    install_path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_default();
            if prefix.is_empty() {
                continue;
            }
            // A `<name>@inline` setting wins; otherwise the manifest's `defaultEnabled` decides.
            let enabled = settings
                .enabled_plugins
                .get(&format!("{prefix}@inline"))
                .copied()
                .or_else(|| {
                    manifest
                        .as_ref()
                        .and_then(|manifest| manifest.default_enabled)
                })
                .unwrap_or(true);
            let key = plugin_name_key(&prefix);
            // Managed entries, enabled or not, lock the name against inline copies.
            if !enabled || settings.managed_plugin_names.contains(&key) {
                continue;
            }
            names.insert(key);
            roots.extend(install_skill_roots(
                &install_path,
                "user",
                &prefix,
                manifest.as_ref(),
                None,
            ));
        }
    }
    (roots, names)
}

/// `CLAUDE_CODE_PLUGIN_DIRS` from the user or managed settings `env`, the
/// managed file winning, else the inherited environment.
fn plugin_dirs_value(config_dir: &Path, environment: &SkillEnvironment) -> Option<String> {
    let files = [
        Some(config_dir.join("settings.json")),
        managed_settings_path(environment),
    ];
    files
        .iter()
        .flatten()
        .rev()
        .find_map(|path| {
            let settings = parse_lenient_json(&read_text(path)?)?;
            settings
                .get("env")?
                .get(PLUGIN_DIRS_ENV)?
                .as_str()
                .map(str::to_owned)
        })
        .or_else(|| environment.var(PLUGIN_DIRS_ENV))
}

/// A plugin folder itself, or else the manifest-bearing plugins directly
/// inside it, sorted.
fn expand_plugin_directory(directory: &Path) -> Vec<PathBuf> {
    let is_plugin = [".claude-plugin/plugin.json", "skills", "SKILL.md"]
        .iter()
        .any(|component| exists(&directory.join(component)));
    if is_plugin {
        return vec![directory.to_path_buf()];
    }
    let mut children = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|child| exists(&child.join(".claude-plugin/plugin.json")))
        .collect::<Vec<_>>();
    children.sort();
    children
}
