use std::collections::HashMap;

use git2::Diff;

use super::super::git_diff_paths::GitPathContext;
use super::git_diff_render::render_diff_deltas;
use super::{
    append_combined_diff_file, commit_diff_file, commit_diff_selections, GitChangeStatus,
    GitDiffResult, GitError,
};

/// Renders every file of a commit range, loading each delta only for its own
/// file and none after the combined size limit is reached.
pub(super) fn commit_diff_files(
    paths: &GitPathContext,
    diff: &Diff<'_>,
) -> Result<GitDiffResult, GitError> {
    let selections = commit_diff_selections(diff)?;
    // One path can own several deltas: a type change is a deletion plus an
    // addition, and names that are not UTF-8 can become equal.
    let mut deltas_by_path = HashMap::<&str, Vec<usize>>::new();
    let mut first_match = HashMap::<&str, usize>::new();
    for (index, selection) in selections.iter().enumerate() {
        deltas_by_path
            .entry(&selection.path)
            .or_default()
            .push(index);
        first_match.entry(&selection.path).or_insert(index);
        if selection.status == GitChangeStatus::Renamed {
            if let Some(old_path) = selection.old_path.as_deref() {
                first_match.entry(old_path).or_insert(index);
            }
        }
    }

    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    let mut truncated = false;
    for requested in &selections {
        let selection = &selections[first_match[requested.path.as_str()]];
        let rendered = render_diff_deltas(diff, &deltas_by_path[selection.path.as_str()])?;
        let Some(file) = commit_diff_file(paths, selection, rendered) else {
            continue;
        };
        if append_combined_diff_file(&mut files, &mut total_bytes, &mut truncated, file) {
            break;
        }
    }
    Ok(GitDiffResult { files, truncated })
}

#[cfg(test)]
#[path = "git_commit_diff_files_tests.rs"]
mod tests;
