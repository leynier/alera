//! Status entries paired with the exact bytes of their names.
//!
//! A path crosses the bridge and the wire as text, and a Git name that is not
//! valid UTF-8 has no exact text. Everything that writes MUST use these bytes
//! and never `GitChangeEntry::path`, which can be the name of another file.

use git2::{Delta, FileMode, Repository, Status, StatusEntry, StatusOptions};

use super::{
    area_sort_key, has_staged_status, has_unstaged_status, status_entry_to_change, status_options,
    GitChangeArea, GitChangeEntry, GitChangeStatus, GitError, GitPathContext, GitSubmoduleStatus,
};

/// One change with its workspace-relative names as Git stores them.
pub(in crate::source_control) struct ExactChange {
    pub(in crate::source_control) entry: GitChangeEntry,
    pub(in crate::source_control) path: Vec<u8>,
    pub(in crate::source_control) old_path: Option<Vec<u8>>,
}

/// The changes of a workspace, or only those at or below one exact repository
/// path.
pub(in crate::source_control) fn exact_changes(
    repo: &Repository,
    paths: &GitPathContext,
    repo_path: Option<&[u8]>,
) -> Result<Vec<ExactChange>, GitError> {
    let mut options = status_options();
    if let Some(repo_path) = repo_path {
        options.disable_pathspec_match(true).pathspec(repo_path);
    }
    changes_with_options(repo, paths, &mut options)
}

pub(super) fn changes_with_options(
    repo: &Repository,
    paths: &GitPathContext,
    options: &mut StatusOptions,
) -> Result<Vec<ExactChange>, GitError> {
    let statuses = repo.statuses(Some(options)).map_err(GitError::from_git2)?;
    let mut changes = Vec::new();
    for entry in statuses.iter() {
        changes.extend(exact_change(repo, paths, &entry, GitChangeArea::Staged)?);
        if let Some(change) = exact_change(repo, paths, &entry, GitChangeArea::Untracked)? {
            changes.push(change);
            continue;
        }
        changes.extend(exact_change(repo, paths, &entry, GitChangeArea::Unstaged)?);
    }
    changes.sort_by(|a, b| {
        area_sort_key(a.entry.area)
            .cmp(&area_sort_key(b.entry.area))
            .then_with(|| a.entry.path.cmp(&b.entry.path))
    });
    Ok(changes)
}

/// Whether the work tree of [repo] has any staged, unstaged or untracked change.
pub(super) fn has_changes(repo: &Repository) -> Result<bool, GitError> {
    let statuses = repo
        .statuses(Some(&mut status_options()))
        .map_err(GitError::from_git2)?;
    let changed = statuses.iter().any(|entry| {
        let status = entry.status();
        has_staged_status(status) || has_unstaged_status(status) || status.contains(Status::WT_NEW)
    });
    Ok(changed)
}

fn exact_change(
    repo: &Repository,
    paths: &GitPathContext,
    entry: &StatusEntry<'_>,
    area: GitChangeArea,
) -> Result<Option<ExactChange>, GitError> {
    let Some(mut change) = status_entry_to_change(repo, paths, entry, area)? else {
        return Ok(None);
    };
    let delta = match area {
        GitChangeArea::Staged => entry.head_to_index(),
        _ => entry.index_to_workdir().or_else(|| entry.head_to_index()),
    };
    let Some(delta) = delta else {
        return Ok(None);
    };
    let (old_file, new_file) = (delta.old_file(), delta.new_file());
    let workspace_name = |name: Option<&[u8]>| {
        name.and_then(|name| paths.exact_workspace_path(name))
            .map(<[u8]>::to_vec)
    };
    let old_path = matches!(delta.status(), Delta::Renamed | Delta::Copied)
        .then(|| workspace_name(old_file.path_bytes()))
        .flatten();
    let path = workspace_name(new_file.path_bytes().or_else(|| old_file.path_bytes())).or_else(
        // A file moved out of the workspace is shown under its old name.
        || {
            old_path
                .clone()
                .filter(|_| change.status == GitChangeStatus::Renamed)
        },
    );
    let Some(path) = path else {
        return Ok(None);
    };
    if std::str::from_utf8(&paths.exact_repo_path(&path)).is_err() {
        // The text lookup can only have found another submodule.
        let gitlink = [old_file.mode(), new_file.mode()].contains(&FileMode::Commit);
        change.submodule = gitlink.then(|| {
            let commit_changed = old_file.id() != new_file.id();
            GitSubmoduleStatus {
                commit_changed,
                tracked_changes: !commit_changed,
                untracked_changes: false,
                inspectable: false,
            }
        });
    }
    let old_path = old_path.filter(|_| change.old_path.is_some());
    Ok(Some(ExactChange {
        entry: change,
        path,
        old_path,
    }))
}
