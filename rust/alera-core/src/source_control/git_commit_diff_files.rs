use git2::{Diff, Oid, Repository};

use super::super::git_diff_paths::GitPathContext;
use super::git_diff_changes::{
    diff_changes, find_change, find_rename_from, DiffChange, DiffSelection,
};
use super::git_diff_render::{render_diff_deltas, RenderedDiff};
use super::{
    append_combined_diff_file, diff_for_commit_range, visible_workspace_path, GitChangeArea,
    GitDiffFile, GitDiffResult, GitError,
};

/// Renders every file of a commit range, loading each delta only for its own
/// file and none after the combined size limit is reached.
pub(super) fn commit_diff_files(
    paths: &GitPathContext,
    diff: &Diff<'_>,
) -> Result<GitDiffResult, GitError> {
    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    let mut truncated = false;
    for change in diff_changes(diff, GitChangeArea::Staged)? {
        let rendered = render_diff_deltas(diff, &change.deltas)?;
        let Some(file) = commit_diff_file(paths, &change.selection, rendered) else {
            continue;
        };
        if append_combined_diff_file(&mut files, &mut total_bytes, &mut truncated, file) {
            break;
        }
    }
    Ok(GitDiffResult { files, truncated })
}

/// Renders one file of a commit range as [`commit_diff_files`] shows it.
pub(super) fn commit_diff_file_for_path(
    repo: &Repository,
    paths: &GitPathContext,
    (parent_oid, commit_oid): (Option<Oid>, Oid),
    repo_path: &str,
    old_repo_path: Option<&str>,
) -> Result<Option<GitDiffFile>, GitError> {
    let find = |diff: &Diff<'_>| -> Result<Option<DiffChange>, GitError> {
        let changes = diff_changes(diff, GitChangeArea::Staged)?;
        let renamed = || old_repo_path.and_then(|old| find_rename_from(&changes, old));
        Ok(find_change(&changes, repo_path).or_else(renamed).cloned())
    };
    let pathspecs = [repo_path, old_repo_path.unwrap_or("")];
    let mut diff = diff_for_commit_range(repo, parent_oid, commit_oid, &pathspecs)?;
    let mut change = find(&diff)?;
    if change.as_ref().is_some_and(DiffChange::is_type_change) {
        // The old file may have moved to a path that this diff does not have.
        diff = diff_for_commit_range(repo, parent_oid, commit_oid, &[])?;
        change = find(&diff)?;
    }
    let Some(change) = change else {
        return Ok(None);
    };
    let rendered = render_diff_deltas(&diff, &change.deltas)?;
    Ok(commit_diff_file(paths, &change.selection, rendered))
}

fn commit_diff_file(
    paths: &GitPathContext,
    selection: &DiffSelection,
    rendered: RenderedDiff,
) -> Option<GitDiffFile> {
    let path = visible_workspace_path(
        paths,
        &selection.path,
        selection.old_path.as_deref(),
        selection.status,
    )?;
    Some(GitDiffFile {
        path,
        old_path: selection
            .old_path
            .as_deref()
            .and_then(|old_path| paths.to_workspace_path(old_path)),
        area: GitChangeArea::Staged,
        status: selection.status,
        lines: rendered.lines,
        added: Some(rendered.added),
        removed: Some(rendered.removed),
        is_binary: rendered.is_binary,
        is_large: false,
        is_gitlink: false,
        truncated: rendered.truncated,
        line_preview_truncated: rendered.line_preview_truncated,
    })
}

#[cfg(test)]
#[path = "git_commit_diff_files_tests.rs"]
mod tests;
