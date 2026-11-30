//! A private profile isolates credentials, hooks and MCP servers, but threads
//! still follow the user's global rules and skills, after T3 Code
//! `e923b5d8d8`: each launch links `AGENTS.md`, `GEMINI.md`,
//! `config/skills.json` and the user skill folders of `~/.gemini` into the
//! profile. A file or folder the profile owns is left alone, and a link
//! whose target is gone is removed.

use crate::{antigravity_user_home, AntigravityProviderConfig};
use std::path::{Path, PathBuf};

const LINKED_DIRECTORIES: &[&[&str]] = &[&["config", "skills"], &["antigravity-cli", "skills"]];
const LINKED_FILES: &[&[&str]] = &[&["AGENTS.md"], &["GEMINI.md"], &["config", "skills.json"]];

/// Links the user's Gemini configuration into the configured profile. A
/// link that cannot be made leaves the profile as it was.
pub fn link_user_config(config: &AntigravityProviderConfig) {
    let (Some(profile), Some(home)) = (&config.profile_dir, antigravity_user_home(config)) else {
        return;
    };
    link_user_config_at(profile, &home.join(".gemini"));
}

pub fn link_user_config_at(profile: &Path, user_gemini: &Path) {
    if same_folder(profile, user_gemini) {
        return;
    }
    for (segments, directory) in LINKED_DIRECTORIES
        .iter()
        .map(|segments| (segments, true))
        .chain(LINKED_FILES.iter().map(|segments| (segments, false)))
    {
        let link = join(profile, segments);
        let target = join(user_gemini, segments);
        let _ = link_one(&link, &target, directory);
    }
}

fn join(root: &Path, segments: &[&str]) -> PathBuf {
    segments
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn same_folder(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

fn link_one(link: &Path, target: &Path, directory: bool) -> std::io::Result<()> {
    let existing = std::fs::symlink_metadata(link).ok();
    let linked_to = existing
        .as_ref()
        .filter(|meta| meta.file_type().is_symlink())
        .and_then(|_| std::fs::read_link(link).ok());
    let target_kind_matches =
        std::fs::metadata(target).is_ok_and(|meta| meta.is_dir() == directory);
    if !target_kind_matches {
        if linked_to.is_some() {
            remove_link(link)?;
        }
        return Ok(());
    }
    match (&existing, &linked_to) {
        (_, Some(current)) if current == target => return Ok(()),
        (_, Some(_)) => remove_link(link)?,
        // The runtime creates an empty folder where the link was missing;
        // a folder with content is the profile's own.
        (Some(meta), None) if meta.is_dir() && directory => std::fs::remove_dir(link)?,
        (Some(_), None) => return Ok(()),
        (None, _) => {}
    }
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)?;
    }
    symlink(target, link, directory)
}

fn remove_link(link: &Path) -> std::io::Result<()> {
    std::fs::remove_file(link).or_else(|_| std::fs::remove_dir(link))
}

#[cfg(unix)]
fn symlink(target: &Path, link: &Path, _directory: bool) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// File links need elevation or Developer Mode on Windows; folders link as
/// directory symlinks where allowed, and otherwise the profile keeps its own.
#[cfg(windows)]
fn symlink(target: &Path, link: &Path, directory: bool) -> std::io::Result<()> {
    if directory {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn links_user_rules_and_skills_and_keeps_what_the_profile_owns() {
        let root = tempfile::tempdir().unwrap();
        let user = root.path().join("home/.gemini");
        let profile = root.path().join("profile");
        std::fs::create_dir_all(user.join("config/skills/review")).unwrap();
        std::fs::write(user.join("GEMINI.md"), "rules").unwrap();
        std::fs::write(user.join("AGENTS.md"), "agents").unwrap();
        // The runtime's placeholder folder, and a file the profile owns.
        std::fs::create_dir_all(profile.join("config/skills")).unwrap();
        std::fs::write(profile.join("AGENTS.md"), "own").unwrap();
        link_user_config_at(&profile, &user);
        assert_eq!(
            std::fs::read_to_string(profile.join("GEMINI.md")).unwrap(),
            "rules"
        );
        assert_eq!(
            std::fs::read_to_string(profile.join("AGENTS.md")).unwrap(),
            "own"
        );
        assert!(profile.join("config/skills/review").is_dir());
        assert!(!profile.join("antigravity-cli/skills").exists());
        std::fs::remove_file(user.join("GEMINI.md")).unwrap();
        link_user_config_at(&profile, &user);
        assert!(std::fs::symlink_metadata(profile.join("GEMINI.md")).is_err());
    }
}
