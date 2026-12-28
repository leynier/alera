use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use git2::{Diff, Repository};

use super::{
    change_status_for_delta, delta_path, diff_file_for_area, diff_file_outside_submodules,
    diff_for_area, git_diff_render::render_diff_for_path, old_path_for_delta,
    selected_delta_matches_path, visible_workspace_path, DiffSelection, GitChangeArea,
    GitChangeStatus, GitDiffFile, GitError, GitPathContext,
};

/// What the combined diff learns from scanning the whole repository, kept so
/// that each scan runs once per request instead of once per changed file.
#[derive(Default)]
pub(super) struct WorktreeChanges {
    submodule_paths: Option<Vec<PathBuf>>,
    unstaged: Option<AreaSelections>,
    staged: Option<AreaSelections>,
}

impl WorktreeChanges {
    /// Same answer as `diff_file_for_area`.
    pub(super) fn diff_file(
        &mut self,
        repo: &Repository,
        paths: &GitPathContext,
        workspace_file_path: &str,
        area: GitChangeArea,
    ) -> Result<Option<GitDiffFile>, GitError> {
        let repo_path = paths.to_repo_path(workspace_file_path);
        if self.is_in_submodule(repo, &repo_path)? {
            return diff_file_for_area(repo, paths, workspace_file_path, area);
        }
        let selections = match area {
            GitChangeArea::Untracked => {
                return diff_file_outside_submodules(repo, paths, workspace_file_path, area)
            }
            GitChangeArea::Unstaged => &mut self.unstaged,
            GitChangeArea::Staged => &mut self.staged,
        };
        let selections = match selections {
            Some(selections) => selections,
            None => selections.insert(AreaSelections::scan(repo, area)?),
        };
        let Some(selection) = selections.find(&repo_path) else {
            return Ok(None);
        };
        let mut diff = diff_for_selection(repo, selection, area)?;
        if changed_since_scan(&diff, selection, area)? {
            return diff_file_outside_submodules(repo, paths, workspace_file_path, area);
        }
        diff_file_for_selection(paths, selection, area, &mut diff)
    }

    fn is_in_submodule(&mut self, repo: &Repository, repo_path: &str) -> Result<bool, GitError> {
        let submodule_paths = match &mut self.submodule_paths {
            Some(submodule_paths) => submodule_paths,
            None => self.submodule_paths.insert(submodule_paths(repo)?),
        };
        Ok(submodule_paths
            .iter()
            .any(|submodule_path| Path::new(repo_path).starts_with(submodule_path)))
    }
}

pub(super) fn selected_delta_for_area(
    repo: &Repository,
    file_path: &str,
    area: GitChangeArea,
) -> Result<Option<DiffSelection>, GitError> {
    let diff = diff_for_area(repo, &[], area)?;
    for delta in diff.deltas() {
        let new_path = delta_path(&delta, false)?;
        let old_path = old_path_for_delta(&delta)?;
        let delta_status = delta.status();
        if selected_delta_matches_path(delta_status, &new_path, old_path.as_deref(), file_path) {
            return Ok(Some(DiffSelection {
                path: new_path,
                old_path,
                status: change_status_for_delta(delta_status, area),
            }));
        }
    }
    Ok(None)
}

pub(super) fn diff_for_selection<'repo>(
    repo: &'repo Repository,
    selection: &DiffSelection,
    area: GitChangeArea,
) -> Result<Diff<'repo>, GitError> {
    let mut pathspecs = vec![selection.path.as_str()];
    if let Some(old_path) = selection.old_path.as_deref() {
        pathspecs.push(old_path);
    }
    diff_for_area(repo, &pathspecs, area)
}

pub(super) fn diff_file_for_selection(
    paths: &GitPathContext,
    selection: &DiffSelection,
    area: GitChangeArea,
    diff: &mut Diff<'_>,
) -> Result<Option<GitDiffFile>, GitError> {
    let rendered = render_diff_for_path(diff, &selection.path)?;
    if rendered.lines.is_empty() {
        return Ok(None);
    }
    let Some(path) = visible_workspace_path(
        paths,
        &selection.path,
        selection.old_path.as_deref(),
        selection.status,
    ) else {
        return Ok(None);
    };
    Ok(Some(GitDiffFile {
        path,
        old_path: selection
            .old_path
            .as_deref()
            .and_then(|old_path| paths.to_workspace_path(old_path)),
        area,
        status: selection.status,
        lines: rendered.lines,
        added: Some(rendered.added),
        removed: Some(rendered.removed),
        is_binary: rendered.is_binary,
        is_large: false,
        is_gitlink: false,
        truncated: rendered.truncated,
        line_preview_truncated: rendered.line_preview_truncated,
    }))
}

/// Reads the whole index and the HEAD tree to find every submodule.
fn submodule_paths(repo: &Repository) -> Result<Vec<PathBuf>, GitError> {
    #[cfg(test)]
    count_repository_scan();
    let submodules = repo.submodules().map_err(GitError::from_git2)?;
    Ok(submodules
        .iter()
        .map(|submodule| {
            let components = submodule.path().components();
            let path: PathBuf = components
                .filter(|component| matches!(component, Component::Normal(_)))
                .collect();
            // Status paths are lossy text, so they are compared as such.
            PathBuf::from(path.to_string_lossy().into_owned())
        })
        .collect())
}

struct AreaSelections {
    selections: Vec<DiffSelection>,
    by_path: HashMap<String, usize>,
}

impl AreaSelections {
    fn scan(repo: &Repository, area: GitChangeArea) -> Result<Self, GitError> {
        let diff = diff_for_area(repo, &[], area)?;
        let mut selections = Vec::new();
        let mut by_path = HashMap::new();
        for (index, delta) in diff.deltas().enumerate() {
            let selection = DiffSelection {
                path: delta_path(&delta, false)?,
                old_path: old_path_for_delta(&delta)?,
                status: change_status_for_delta(delta.status(), area),
            };
            // The first delta that names a path wins, as in `selected_delta_for_area`.
            by_path.entry(selection.path.clone()).or_insert(index);
            if selection.status == GitChangeStatus::Renamed {
                if let Some(old_path) = &selection.old_path {
                    by_path.entry(old_path.clone()).or_insert(index);
                }
            }
            selections.push(selection);
        }
        Ok(Self {
            selections,
            by_path,
        })
    }

    fn find(&self, repo_path: &str) -> Option<&DiffSelection> {
        self.by_path
            .get(repo_path)
            .map(|index| &self.selections[*index])
    }
}

/// True when the file's own diff, read just now, no longer agrees with the
/// scan. A path that left the diff needs no new scan: it renders no lines.
fn changed_since_scan(
    diff: &Diff<'_>,
    selection: &DiffSelection,
    area: GitChangeArea,
) -> Result<bool, GitError> {
    for delta in diff.deltas() {
        if delta_path(&delta, false)? != selection.path {
            continue;
        }
        let status = change_status_for_delta(delta.status(), area);
        // Alone with its source, a copy of a renamed file reads as the rename.
        return Ok(status != selection.status
            && (selection.status, status) != (GitChangeStatus::Copied, GitChangeStatus::Renamed));
    }
    Ok(false)
}

#[cfg(test)]
thread_local! {
    static REPOSITORY_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(super) fn count_repository_scan() {
    REPOSITORY_SCANS.set(REPOSITORY_SCANS.get() + 1);
}

#[cfg(test)]
#[path = "git_worktree_changes_tests.rs"]
mod git_worktree_changes_tests;
