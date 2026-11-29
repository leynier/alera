//! Skill roots of the enabled Claude Code plugins, from the install registry
//! and each plugin manifest (T3 Code's `discoverPluginSkillRoots`).

use super::discovery::SkillRoot;
use super::environment::SkillEnvironment;
use super::paths::{exists, is_inside, join, read_text, real_path, resolve, utf16_order};
use super::settings::{find_repository_root, parse_gitfile_target};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

struct InstallRecord {
    shared: bool,
    install_path: String,
    project_path: Option<String>,
}

pub(crate) fn plugin_skill_roots(
    config_dir: &Path,
    environment: &SkillEnvironment,
    enabled_plugins: &HashMap<String, bool>,
    inline_names: &HashSet<String>,
) -> Vec<SkillRoot> {
    let cwd = environment.cwd();
    let plugins_path = match environment
        .var("CLAUDE_CODE_PLUGIN_CACHE_DIR")
        .filter(|directory| !directory.is_empty())
    {
        Some(directory) => resolve(cwd, &environment.expand_home(&directory)),
        None => join(config_dir, &["plugins"]),
    };
    let Some(installed) = read_installed_plugins(&plugins_path.join("installed_plugins.json"))
    else {
        return Vec::new();
    };
    let mut marketplaces = Marketplaces::new(&plugins_path);
    // The CLI's process.cwd() resolves symlinks; registry projectPath values remain lexical.
    let workspace = cwd.map(|cwd| real_path(cwd).unwrap_or_else(|| resolve(None, cwd)));
    let repository_root = workspace.as_deref().and_then(plugin_repository_root);
    let mut roots = Vec::new();
    for (key, entries) in installed {
        if enabled_plugins.get(&key) != Some(&true) {
            continue;
        }
        let applicable: Vec<InstallRecord> = entries
            .iter()
            .filter_map(decode_install_record)
            .filter(|record| {
                if record.shared {
                    return true;
                }
                let (Some(project), Some(workspace)) = (&record.project_path, &workspace) else {
                    return false;
                };
                if &resolve(None, Path::new(project)) == workspace {
                    return true;
                }
                repository_root.is_some()
                    && plugin_repository_root(Path::new(project)) == repository_root
            })
            .collect();
        // The native loader keeps registry order, preferring the first install that exists.
        let Some(install) = applicable
            .iter()
            .find(|record| exists(&resolve(cwd, Path::new(&record.install_path))))
            .or_else(|| applicable.first())
        else {
            continue;
        };
        let scope = if install.shared { "user" } else { "project" };
        let install_path = resolve(cwd, Path::new(&install.install_path));
        let manifest = read_manifest(&install_path);
        let prefix = manifest
            .as_ref()
            .and_then(|manifest| manifest.name.clone())
            .unwrap_or_else(|| key.split('@').next().unwrap_or_default().to_string());
        // An enabled inline plugin replaces an installed one of the same name.
        if prefix.is_empty() || inline_names.contains(&plugin_name_key(&prefix)) {
            continue;
        }
        let entry_skills = key
            .rsplit_once('@')
            .filter(|(plugin, _)| !plugin.is_empty())
            .and_then(|(plugin, marketplace)| marketplaces.root_entry_skills(marketplace, plugin));
        roots.extend(install_skill_roots(
            &install_path,
            scope,
            &prefix,
            manifest.as_ref(),
            entry_skills,
        ));
    }
    roots
}

/// The skill roots of one plugin folder. A root-sourced marketplace entry's
/// `skills` list replaces the plugin's own, `./` meaning `skills/`
/// (T3 Code e8fb0a0d43); otherwise `skills/`, a lone `SKILL.md`, then the
/// manifest's `skills`.
pub(super) fn install_skill_roots(
    install_path: &Path,
    scope: &'static str,
    prefix: &str,
    manifest: Option<&PluginManifest>,
    entry_skills: Option<Vec<String>>,
) -> Vec<SkillRoot> {
    let root = |directory: PathBuf| SkillRoot {
        directory,
        scope,
        prefix: Some(prefix.to_owned()),
    };
    let default_directory = install_path.join("skills");
    let entry_directories = contained_directories(install_path, &entry_skills.unwrap_or_default());
    if !entry_directories.is_empty() {
        return entry_directories
            .into_iter()
            .map(|directory| {
                root(if directory == install_path {
                    default_directory.clone()
                } else {
                    directory
                })
            })
            .collect();
    }
    let mut roots = Vec::new();
    let has_default_directory = exists(&default_directory);
    if has_default_directory {
        roots.push(root(default_directory));
    }
    let declared = manifest.and_then(|manifest| manifest.skills.clone());
    if declared.is_none() && !has_default_directory && exists(&install_path.join("SKILL.md")) {
        roots.push(root(install_path.to_path_buf()));
    }
    roots.extend(
        contained_directories(install_path, &declared.unwrap_or_default())
            .into_iter()
            .map(root),
    );
    roots
}

/// [relatives] under [install_path] that stay inside it, symlinks included.
fn contained_directories(install_path: &Path, relatives: &[String]) -> Vec<PathBuf> {
    let canonical_install_path = real_path(install_path);
    let mut directories = Vec::new();
    for relative in relatives {
        let directory = resolve(Some(install_path), Path::new(relative));
        let Some(canonical_install_path) = canonical_install_path
            .as_deref()
            .filter(|_| is_inside(install_path, &directory))
        else {
            continue;
        };
        // The native loader rejects roots that escape through a symlink, too.
        if real_path(&directory)
            .is_some_and(|canonical| is_inside(canonical_install_path, &canonical))
        {
            directories.push(directory);
        }
    }
    directories
}

/// Claude compares plugin names NFC-normalized and lowercased; plain
/// lowercase covers the names a composer can invoke.
pub(super) fn plugin_name_key(name: &str) -> String {
    name.to_lowercase()
}

/// The marketplaces `known_marketplaces.json` names, read on demand.
struct Marketplaces {
    known: serde_json::Map<String, Value>,
    entries: HashMap<String, Vec<Value>>,
}

impl Marketplaces {
    fn new(plugins_path: &Path) -> Self {
        let known = read_text(&plugins_path.join("known_marketplaces.json"))
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default();
        Self {
            known,
            entries: HashMap::new(),
        }
    }

    /// The `skills` of [plugin]'s entry in [marketplace], applied only when
    /// the entry's source is the marketplace root.
    fn root_entry_skills(&mut self, marketplace: &str, plugin: &str) -> Option<Vec<String>> {
        if !self.entries.contains_key(marketplace) {
            let plugins = self
                .known
                .get(marketplace)
                .and_then(|known| known.get("installLocation")?.as_str())
                .filter(|location| !location.is_empty())
                .and_then(|location| {
                    read_text(&Path::new(location).join(".claude-plugin/marketplace.json"))
                })
                .and_then(|text| serde_json::from_str::<Value>(&text).ok())
                .and_then(|manifest| manifest.get("plugins")?.as_array().cloned())
                .unwrap_or_default();
            self.entries.insert(marketplace.to_owned(), plugins);
        }
        let entry = self
            .entries
            .get(marketplace)?
            .iter()
            .find(|entry| entry.get("name").and_then(Value::as_str) == Some(plugin))?;
        let root_source = entry
            .get("source")?
            .as_str()?
            .split(['/', '\\'])
            .all(|segment| segment.is_empty() || segment == ".");
        if !root_source {
            return None;
        }
        match entry.get("skills")? {
            Value::String(skill) => Some(vec![skill.clone()]),
            Value::Array(skills) => skills
                .iter()
                .map(|skill| skill.as_str().map(str::to_owned))
                .collect(),
            _ => None,
        }
    }
}

/// `{ plugins: Record<string, unknown[]> }`, sorted by key the way
/// `Object.entries(...).sort()` orders `key,entries` strings.
fn read_installed_plugins(path: &Path) -> Option<Vec<(String, Vec<Value>)>> {
    let Value::Object(mut root) = serde_json::from_str(&read_text(path)?).ok()? else {
        return None;
    };
    let Value::Object(plugins) = root.remove("plugins")? else {
        return None;
    };
    let mut installed = plugins
        .into_iter()
        .map(|(key, entries)| match entries {
            Value::Array(entries) => Some((key, entries)),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    installed
        .sort_by(|(left, _), (right, _)| utf16_order(&format!("{left},"), &format!("{right},")));
    Some(installed)
}

fn decode_install_record(entry: &Value) -> Option<InstallRecord> {
    let shared = match entry.get("scope")?.as_str()? {
        "user" | "managed" => true,
        "project" | "local" => false,
        _ => return None,
    };
    let install_path = non_empty_text(entry.get("installPath")?)?;
    let project_path = match entry.get("projectPath") {
        None => None,
        Some(value) => Some(non_empty_text(value)?),
    };
    entry.is_object().then_some(InstallRecord {
        shared,
        install_path,
        project_path,
    })
}

pub(super) struct PluginManifest {
    pub(super) name: Option<String>,
    skills: Option<Vec<String>>,
    pub(super) default_enabled: Option<bool>,
}

/// The `.claude-plugin/plugin.json` of [install_path]. An invalid manifest
/// counts as none, dropping its name and skills alike.
pub(super) fn read_manifest(install_path: &Path) -> Option<PluginManifest> {
    let path = join(install_path, &[".claude-plugin", "plugin.json"]);
    let manifest: Value = serde_json::from_str(&read_text(&path)?).ok()?;
    if !manifest.is_object() {
        return None;
    }
    let name = match manifest.get("name") {
        None => None,
        Some(value) => Some(non_empty_text(value)?),
    };
    let skills = match manifest.get("skills") {
        None => None,
        Some(Value::String(skill)) => Some(vec![skill.clone()]),
        Some(Value::Array(skills)) => Some(
            skills
                .iter()
                .map(|skill| skill.as_str().map(str::to_owned))
                .collect::<Option<Vec<_>>>()?,
        ),
        Some(_) => return None,
    };
    let default_enabled = manifest.get("defaultEnabled").and_then(Value::as_bool);
    Some(PluginManifest {
        name,
        skills,
        default_enabled,
    })
}

fn non_empty_text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// The repository whose plugin records apply to [cwd]. Claude shares plugin
/// install records across linked worktrees, using their common repository.
fn plugin_repository_root(cwd: &Path) -> Option<PathBuf> {
    let root = find_repository_root(cwd)?;
    let git_path = root.join(".git");
    let git_file = read_text(&git_path).unwrap_or_default();
    let Some(git_directory) = parse_gitfile_target(&git_file) else {
        return Some(root);
    };
    let git_directory = resolve(Some(&root), Path::new(git_directory));
    let common_file = read_text(&git_directory.join("commondir")).unwrap_or_default();
    let worktree_file = read_text(&git_directory.join("gitdir")).unwrap_or_default();
    if common_file.trim().is_empty() || worktree_file.trim().is_empty() {
        return Some(root);
    }
    let common_directory = resolve(Some(&git_directory), Path::new(common_file.trim()));
    let backlink = real_path(&resolve(
        Some(&git_directory),
        Path::new(worktree_file.trim()),
    ));
    let worktree_git_path = real_path(&git_path);
    if git_directory.parent() != Some(common_directory.join("worktrees").as_path())
        || backlink.is_none()
        || backlink != worktree_git_path
    {
        return Some(root);
    }
    if common_directory
        .file_name()
        .is_some_and(|name| name == ".git")
    {
        return common_directory.parent().map(Path::to_path_buf);
    }
    Some(common_directory)
}
