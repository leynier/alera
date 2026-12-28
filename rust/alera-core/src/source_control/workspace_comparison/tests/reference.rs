//! The comparison as it was when it stored every file, to compare results with.
//! It writes to the repository, so it runs after the comparison under test.

use git2::IndexAddOption;

use super::*;

pub(super) fn reference_comparison(
    path: &str,
    base_ref: Option<String>,
    renames: bool,
    before_read: &mut dyn FnMut(&Path),
) -> Result<GitWorkspaceComparison, GitError> {
    let repo = open_repo(path)?;
    let head = current_head_commit(&repo)?;
    let head_ref = match repo.head() {
        Ok(head) => head.name().unwrap().to_string(),
        Err(_) => {
            let head = repo.find_reference("HEAD").unwrap();
            head.symbolic_target().unwrap().unwrap().to_string()
        }
    };
    let base_oid = match (head.as_ref(), base_ref.as_deref()) {
        (Some(head), Some(base)) => {
            let commit = repo
                .revparse_single(base)
                .and_then(|object| object.peel_to_commit())
                .unwrap();
            let base = repo.merge_base(head.id(), commit.id()).unwrap();
            repo.find_commit(base).unwrap().tree_id()
        }
        (Some(head), None) => head.tree_id(),
        (None, _) => repo.treebuilder(None).unwrap().write().unwrap(),
    };
    let (tree_oid, index_oid) = stored_snapshot(&repo, before_read)?;
    let mut comparison = GitWorkspaceComparison {
        base_ref,
        base_oid: base_oid.to_string(),
        head_oid: head.map(|head| head.id().to_string()),
        head_ref,
        tree_oid: tree_oid.to_string(),
        index_oid: index_oid.to_string(),
        entries: Vec::new(),
        added: 0,
        removed: 0,
    };
    let paths = GitPathContext::new(&repo, path)?;
    let diff = reference_diff(&repo, &comparison, &paths, renames)?;
    for (position, delta) in diff.deltas().enumerate() {
        let new_path = delta.new_file().path().unwrap().to_string_lossy();
        let Some(file_path) = paths.to_workspace_path(&new_path) else {
            continue;
        };
        let patch = Patch::from_diff(&diff, position).map_err(GitError::from_git2)?;
        let stats = patch.map(|patch| patch.line_stats().unwrap());
        let is_binary = delta.flags().contains(DiffFlags::BINARY);
        let added = (!is_binary).then_some(stats.map_or(0, |(_, added, _)| added as u32));
        let removed = (!is_binary).then_some(stats.map_or(0, |(_, _, removed)| removed as u32));
        comparison.added += added.unwrap_or(0);
        comparison.removed += removed.unwrap_or(0);
        let old_path = delta.old_file().path().unwrap().to_string_lossy();
        comparison.entries.push(GitChangeEntry {
            path: file_path,
            old_path: (delta.status() == Delta::Renamed)
                .then(|| paths.to_workspace_path(&old_path))
                .flatten(),
            area: GitChangeArea::Unstaged,
            status: match delta.status() {
                Delta::Added => GitChangeStatus::Added,
                Delta::Deleted => GitChangeStatus::Deleted,
                Delta::Renamed => GitChangeStatus::Renamed,
                Delta::Modified => GitChangeStatus::Modified,
                other => panic!("{other:?}"),
            },
            added,
            removed,
            is_binary,
            is_large: false,
            submodule: None,
        });
    }
    Ok(comparison)
}

fn stored_snapshot(
    repo: &Repository,
    before_read: &mut dyn FnMut(&Path),
) -> Result<(Oid, Oid), GitError> {
    let mut original = repo.index().map_err(GitError::from_git2)?;
    let index_oid = original.write_tree().map_err(GitError::from_git2)?;
    let mut index = Index::new().map_err(GitError::from_git2)?;
    for entry in original.iter() {
        index.add(&entry).map_err(GitError::from_git2)?;
    }
    repo.set_index(&mut index).map_err(GitError::from_git2)?;
    let mut matched = |path: &Path, _: &[u8]| {
        before_read(path);
        0
    };
    let result = (|| {
        index.update_all(["*"], Some(&mut matched))?;
        index.add_all(["*"], IndexAddOption::DEFAULT, Some(&mut matched))?;
        index.write_tree_to(repo)
    })();
    repo.set_index(&mut original).map_err(GitError::from_git2)?;
    result
        .map(|tree| (tree, index_oid))
        .map_err(GitError::from_git2)
}

fn reference_diff<'a>(
    repo: &'a Repository,
    snapshot: &GitWorkspaceComparison,
    paths: &GitPathContext,
    renames: bool,
) -> Result<Diff<'a>, GitError> {
    let base = parse_oid(&snapshot.base_oid)?;
    let tree = parse_oid(&snapshot.tree_oid)?;
    let mut diff = comparison_diff(repo, base, tree, paths)?;
    if renames {
        diff.find_similar(Some(DiffFindOptions::new().renames(true)))
            .map_err(GitError::from_git2)?;
    }
    Ok(diff)
}

/// The patch of the file that is shown as [file_path], cut like the real one.
pub(super) fn reference_patch(
    path: &str,
    snapshot: &GitWorkspaceComparison,
    file_path: &str,
    renames: bool,
) -> (Vec<u8>, bool) {
    let repo = open_repo(path).unwrap();
    let paths = GitPathContext::new(&repo, path).unwrap();
    let diff = reference_diff(&repo, snapshot, &paths, renames).unwrap();
    let repo_path = paths.to_repo_path(file_path);
    let position = diff
        .deltas()
        .position(|delta| delta.new_file().path().unwrap().to_string_lossy() == repo_path);
    let patch = position.and_then(|position| Patch::from_diff(&diff, position).unwrap());
    let mut patch = patch.map_or(Vec::new(), |mut patch| patch.to_buf().unwrap().to_vec());
    let truncated = patch.len() > file_patch::PATCH_BYTES;
    patch.truncate(file_patch::PATCH_BYTES);
    (patch, truncated)
}
