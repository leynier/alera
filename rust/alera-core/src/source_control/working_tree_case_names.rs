//! Keeps names apart that differ only in case.
//!
//! Git, the disk or both can compare names without case. An action still has to
//! reach only the file its request names, and is refused where that cannot be
//! guaranteed.

use std::collections::{BTreeSet, HashMap, HashSet};

use super::working_tree_named_path::left_unchanged;
use super::*;

#[derive(Default)]
pub(super) struct CaseNames {
    ignores_case: bool,
    disk_has_case: bool,
    /// Every known name or folder that reads like a requested one, by that
    /// name in lower case.
    known: HashMap<Vec<u8>, BTreeSet<Vec<u8>>>,
    tracked: HashSet<Vec<u8>>,
}

impl CaseNames {
    /// Looks up everything Git or the disk could take for one of [names], which
    /// are relative to the repository.
    pub(super) fn find<'a>(
        repo: &Repository,
        names: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Self, GitError> {
        let workdir = repo
            .workdir()
            .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, "bare repository"))?;
        let mut found = Self {
            ignores_case: ignores_case(repo),
            disk_has_case: disk_has_case(workdir),
            ..Self::default()
        };
        if !found.ignores_case && found.disk_has_case {
            return Ok(found);
        }
        let wanted = names
            .into_iter()
            .flat_map(|name| found.compared_names(name))
            .collect::<BTreeSet<_>>();
        for name in &wanted {
            let known = found.known.entry(name.to_ascii_lowercase()).or_default();
            known.insert(name.to_vec());
        }

        let index = repo.index().map_err(GitError::from_git2)?;
        for entry in index.iter() {
            if wanted.contains(entry.path.as_slice()) {
                found.tracked.insert(entry.path.clone());
            }
            for name in found.compared_names(&entry.path) {
                if let Some(known) = found.known.get_mut(&name.to_ascii_lowercase()) {
                    known.insert(name.to_vec());
                }
            }
        }
        if found.disk_has_case {
            found.add_disk_names(workdir, &wanted)?;
        }
        Ok(found)
    }

    /// The name itself and, where two spellings of a folder can both exist,
    /// every folder above it.
    fn compared_names<'a>(&self, name: &'a [u8]) -> Vec<&'a [u8]> {
        let folders = name
            .iter()
            .enumerate()
            .filter(|(_, byte)| self.disk_has_case && **byte == b'/')
            .map(|(end, _)| &name[..end]);
        folders.chain([name]).collect()
    }

    fn add_disk_names(&mut self, workdir: &Path, wanted: &BTreeSet<&[u8]>) -> Result<(), GitError> {
        let parents = wanted
            .iter()
            .map(|name| match name.iter().rposition(|byte| *byte == b'/') {
                Some(end) => &name[..end],
                None => &name[..0],
            })
            .collect::<BTreeSet<_>>();
        for parent in parents {
            let Ok(entries) = std::fs::read_dir(workdir.join(git_path(parent)?)) else {
                continue;
            };
            for entry in entries {
                let file_name = entry.map_err(GitError::from_io)?.file_name();
                let name = child_name(parent, file_name.as_encoded_bytes());
                if let Some(known) = self.known.get_mut(&name.to_ascii_lowercase()) {
                    known.insert(name);
                }
            }
        }
        Ok(())
    }

    /// Whether Git could take one of [names] for a file or folder that is not
    /// among them. The two names of one rename belong together, but not the
    /// folders above them.
    pub(super) fn confuses(&self, names: &[&[u8]]) -> bool {
        // Without case on disk only Git itself keeps the two names apart.
        let is_one_change = |other: &[u8]| self.ignores_case && names.contains(&other);
        names.iter().any(|name| {
            self.compared_names(name).into_iter().any(|part| {
                let others = self.known.get(&part.to_ascii_lowercase());
                others.into_iter().flatten().any(|other| {
                    other != part && !(part == *name && is_one_change(other.as_slice()))
                })
            })
        })
    }

    /// Whether [name] can belong to a tracked file. Such a file is never removed
    /// as an untracked one.
    pub(super) fn may_be_tracked(&self, name: &[u8]) -> bool {
        self.tracked.contains(name) || (!self.disk_has_case && self.confuses(&[name]))
    }

    /// Whether a checkout limited to [scope] would leave it.
    pub(super) fn checkout_leaves(
        &self,
        repo: &Repository,
        scope: &[u8],
    ) -> Result<bool, GitError> {
        if !self.ignores_case || self.disk_has_case {
            return Ok(self.ignores_case);
        }
        let folded = scope.to_ascii_lowercase();
        let index = repo.index().map_err(GitError::from_git2)?;
        let leaves = index.iter().any(|entry| {
            !path_is_in_scope(&entry.path, scope)
                && path_is_in_scope(&entry.path.to_ascii_lowercase(), &folded)
        });
        Ok(leaves)
    }
}

/// Refuses an operation of libgit2 that takes several files at once when it
/// could mix up any of them. Each group holds the names of one change.
pub(super) fn reject_confused_names(
    repo: &Repository,
    groups: &[Vec<Vec<u8>>],
) -> Result<(), GitError> {
    let case_names = CaseNames::find(repo, groups.iter().flatten().map(Vec::as_slice))?;
    let confused = groups
        .iter()
        .filter(|names| case_names.confuses(&names.iter().map(Vec::as_slice).collect::<Vec<_>>()))
        .filter_map(|names| names.last())
        .map(|name| String::from_utf8_lossy(name).into_owned())
        .collect::<Vec<_>>();
    if confused.is_empty() {
        return Ok(());
    }
    Err(left_unchanged(&confused))
}

/// Whether names that differ only in case can exist side by side here. Keeps the
/// full status out of repositories where they cannot.
pub(super) fn can_confuse_names(repo: &Repository) -> Result<bool, GitError> {
    if !ignores_case(repo) {
        return Ok(false);
    }
    if repo.workdir().is_some_and(disk_has_case) {
        return Ok(true);
    }
    let index = repo.index().map_err(GitError::from_git2)?;
    let mut seen = HashSet::new();
    let has_twins = index
        .iter()
        .any(|entry| !seen.insert(entry.path.to_ascii_lowercase()));
    Ok(has_twins)
}

/// The same check before a whole commit is checked out over the current one.
pub(super) fn reject_confused_checkout(
    repo: &Repository,
    target: &git2::Object<'_>,
) -> Result<(), GitError> {
    if !ignores_case(repo) {
        return Ok(());
    }
    let current = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let target = target.peel_to_tree().map_err(GitError::from_git2)?;
    let diff = repo
        .diff_tree_to_tree(current.as_ref(), Some(&target), None)
        .map_err(GitError::from_git2)?;
    reject_confused_names(repo, &diff_names(&diff))
}

/// The names of every change in [diff], one group for each.
pub(super) fn diff_names(diff: &git2::Diff<'_>) -> Vec<Vec<Vec<u8>>> {
    diff.deltas()
        .map(|delta| {
            [delta.old_file().path_bytes(), delta.new_file().path_bytes()]
                .into_iter()
                .flatten()
                .map(<[u8]>::to_vec)
                .collect()
        })
        .collect()
}

fn ignores_case(repo: &Repository) -> bool {
    repo.config()
        .and_then(|config| config.get_bool("core.ignorecase"))
        .unwrap_or(false)
}

/// Every work tree has `.git`, so another spelling shows how the disk compares.
fn disk_has_case(workdir: &Path) -> bool {
    !same_file::is_same_file(workdir.join(".git"), workdir.join(".GIT")).unwrap_or(false)
}
