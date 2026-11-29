//! The settings that shape the skill list: `skillOverrides` and
//! `enabledPlugins`, read across the files Claude Code layers, later files
//! winning, as T3 Code's `readSkillSettings` does.

use super::environment::SkillEnvironment;
use super::lenient_json::parse_lenient_json;
use super::paths::{exists, join, read_text, resolve};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SkillOverride {
    pub enabled: bool,
    pub user_invocation_only: bool,
}

#[derive(Debug, Default)]
pub(crate) struct SkillSettings {
    pub skill_overrides: HashMap<String, SkillOverride>,
    pub enabled_plugins: HashMap<String, bool>,
    /// Plugin names the managed settings enable or disable, which inline
    /// plugins cannot take over.
    pub managed_plugin_names: HashSet<String>,
}

pub(crate) fn read_skill_settings(
    config_dir: &Path,
    environment: &SkillEnvironment,
) -> SkillSettings {
    let mut settings = SkillSettings::default();
    let managed = managed_settings_path(environment);
    for path in settings_paths(config_dir, environment) {
        let Some(contents) = read_text(&path) else {
            continue;
        };
        let Some(file) = parse_lenient_json(&contents).and_then(decode_settings) else {
            continue;
        };
        settings.skill_overrides.extend(file.skill_overrides);
        for (key, enabled) in file.enabled_plugins {
            match enabled.as_bool() {
                Some(enabled) => {
                    if managed.as_ref() == Some(&path) {
                        if let Some((name, _)) = key.split_once('@') {
                            settings
                                .managed_plugin_names
                                .insert(super::plugins::plugin_name_key(name));
                        }
                    }
                    settings.enabled_plugins.insert(key, enabled);
                }
                // Extended formats replace lower-precedence values without enabling the plugin here.
                None => {
                    settings.enabled_plugins.remove(&key);
                }
            }
        }
    }
    settings
}

struct SettingsFile {
    skill_overrides: Vec<(String, SkillOverride)>,
    enabled_plugins: Map<String, Value>,
}

/// The CLI validates the whole override map: one unknown value (or a
/// boolean) makes it drop the file, so its valid siblings are ignored too.
fn decode_settings(value: Value) -> Option<SettingsFile> {
    let Value::Object(mut root) = value else {
        return None;
    };
    let skill_overrides = match root.remove("skillOverrides") {
        None => Vec::new(),
        Some(Value::Object(overrides)) => overrides
            .into_iter()
            .map(|(name, value)| Some((name, parse_override(value.as_str()?)?)))
            .collect::<Option<Vec<_>>>()?,
        Some(_) => return None,
    };
    let enabled_plugins = match root.remove("enabledPlugins") {
        None => Map::new(),
        Some(Value::Object(plugins)) => plugins,
        Some(_) => return None,
    };
    Some(SettingsFile {
        skill_overrides,
        enabled_plugins,
    })
}

fn parse_override(value: &str) -> Option<SkillOverride> {
    let (enabled, user_invocation_only) = match value {
        "off" => (false, false),
        "user-invocable-only" => (true, true),
        "on" | "name-only" => (true, false),
        _ => return None,
    };
    Some(SkillOverride {
        enabled,
        user_invocation_only,
    })
}

/// User, project, project local, repository root local, then managed. From
/// a nested cwd or a linked worktree the CLI reads the root's local file.
pub(crate) fn settings_paths(config_dir: &Path, environment: &SkillEnvironment) -> Vec<PathBuf> {
    let cwd = environment.cwd();
    let mut paths = vec![join(config_dir, &["settings.json"])];
    if let Some(cwd) = cwd {
        paths.push(join(cwd, &[".claude", "settings.json"]));
        paths.push(join(cwd, &[".claude", "settings.local.json"]));
        let local = local_settings_directory(cwd, environment);
        if local != resolve(None, cwd) {
            paths.push(join(&local, &[".claude", "settings.local.json"]));
        }
    }
    paths.extend(managed_settings_path(environment));
    paths
}

pub(crate) fn managed_settings_path(environment: &SkillEnvironment) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some("/Library/Application Support/ClaudeCode/managed-settings.json".into());
    }
    if cfg!(windows) {
        let program_data = environment.var("PROGRAMDATA")?;
        let program_data = program_data.trim();
        return (!program_data.is_empty()).then(|| {
            join(
                Path::new(program_data),
                &["ClaudeCode", "managed-settings.json"],
            )
        });
    }
    Some("/etc/claude-code/managed-settings.json".into())
}

/// The nearest ancestor of [cwd], itself included, that holds `.git`.
pub(crate) fn find_repository_root(cwd: &Path) -> Option<PathBuf> {
    let mut current = resolve(None, cwd);
    loop {
        if exists(&current.join(".git")) {
            return Some(current);
        }
        if !current.pop() {
            return None;
        }
    }
}

/// Git's gitfile: `gitdir: <path>`, with only trailing newlines dropped.
pub(crate) fn parse_gitfile_target(contents: &str) -> Option<&str> {
    let target = contents
        .strip_prefix("gitdir: ")?
        .trim_end_matches(['\r', '\n']);
    (!target.is_empty()).then_some(target)
}

/// Where Claude Code keeps `.claude/settings.local.json`, as T3 Code
/// 05d42458a6: the repository root, the main checkout's for a linked
/// worktree, or the cwd outside a repository, on Windows, or when the root
/// is the home folder.
pub(crate) fn local_settings_directory(cwd: &Path, environment: &SkillEnvironment) -> PathBuf {
    let cwd = resolve(None, cwd);
    if cfg!(windows) {
        return cwd;
    }
    let Some(root) = find_repository_root(&cwd) else {
        return cwd;
    };
    let root = main_checkout_root(&root);
    if environment
        .home()
        .is_some_and(|home| resolve(None, &home) == root)
    {
        cwd
    } else {
        root
    }
}

/// A linked worktree's `.git` file leads to `<main>/.git/worktrees/<name>`,
/// whose `commondir` leads back to `<main>/.git`. A bare repository has no
/// main checkout, so its worktree stays its own root.
fn main_checkout_root(checkout: &Path) -> PathBuf {
    let main = || {
        let pointer = read_text(&checkout.join(".git"))?;
        let git_dir = resolve(Some(checkout), Path::new(parse_gitfile_target(&pointer)?));
        let common = read_text(&git_dir.join("commondir"))?;
        let common = resolve(Some(&git_dir), Path::new(common.trim()));
        if common.file_name()? != ".git" {
            return None;
        }
        common.parent().map(Path::to_path_buf)
    };
    main().unwrap_or_else(|| checkout.to_path_buf())
}
