//! Stage, unstage and discard for a workspace, including its submodule rules.

use super::git_diff_impl::git_exact_changes::{exact_changes, ExactChange};
use super::working_tree_named_path::{git_path, left_unchanged, ActionTarget};
use super::*;

/// A workspace and the part of it one request is about.
struct ScopedAction {
    repo: Repository,
    paths: GitPathContext,
    workspace_path: String,
    file_path: Option<String>,
    target: ActionTarget,
}

impl ScopedAction {
    fn open(workspace_path: String, file_path: Option<String>) -> Result<Self, GitError> {
        let repo = open_repo(&workspace_path)?;
        let paths = GitPathContext::new(&repo, &workspace_path)?;
        let target = ActionTarget::resolve(&repo, &paths, &workspace_path, file_path.as_deref())?;
        Ok(Self {
            repo,
            paths,
            workspace_path,
            file_path,
            target,
        })
    }

    fn changes(&self) -> Result<Vec<ExactChange>, GitError> {
        if let ActionTarget::Gone(_) = self.target {
            return Ok(Vec::new());
        }
        exact_changes(&self.repo, &self.paths, self.target.repo_path())
    }

    /// Lists the whole workspace even for one path, so a rename is still one
    /// change that is found by either of its names.
    fn changes_in_area(&self, area: GitChangeArea) -> Result<Vec<ExactChange>, GitError> {
        let mut changes = exact_changes(&self.repo, &self.paths, None)?;
        changes.retain(|change| change.entry.area == area && self.target.contains(change));
        Ok(changes)
    }

    /// Splits off the changes the action cannot reach by their exact name. For
    /// one path or folder that is an error before anything is written; for a
    /// whole area the rest goes on, and [finish] names what was left.
    fn split_unreachable(
        &self,
        changes: Vec<ExactChange>,
        reachable: impl Fn(&ExactChange) -> bool,
    ) -> Result<(Vec<ExactChange>, Vec<String>), GitError> {
        let (changes, left): (Vec<_>, Vec<_>) = changes.into_iter().partition(reachable);
        let left = left
            .into_iter()
            .map(|change| change.entry.path)
            .collect::<Vec<_>>();
        if !left.is_empty() && !matches!(self.target, ActionTarget::Everything) {
            return Err(left_unchanged(&left));
        }
        Ok((changes, left))
    }

    fn repo_path(&self, workspace_path: &[u8]) -> Vec<u8> {
        self.paths.exact_repo_path(workspace_path)
    }
}

fn finish(left: &[String]) -> Result<(), GitError> {
    if left.is_empty() {
        return Ok(());
    }
    Err(left_unchanged(left))
}

pub fn git_stage(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes()?;
    stage_changes(&action, changes)
}

pub fn git_stage_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes_in_area(area)?;
    stage_changes(&action, changes)
}

pub fn git_unstage(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes()?;
    unstage_changes(&action, changes)
}

pub fn git_unstage_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes_in_area(area)?;
    unstage_changes(&action, changes)
}

pub fn git_discard(path: String, file_path: Option<String>) -> Result<(), GitError> {
    let reject_dirty_submodules = file_path.is_some();
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes()?;
    discard_changes(&action, changes, reject_dirty_submodules)
}

pub fn git_discard_area(
    path: String,
    area: GitChangeArea,
    file_path: Option<String>,
) -> Result<(), GitError> {
    let action = ScopedAction::open(path, file_path)?;
    let changes = action.changes_in_area(area)?;
    discard_changes(&action, changes, false)
}

fn discard_changes(
    action: &ScopedAction,
    mut changes: Vec<ExactChange>,
    reject_dirty_submodules: bool,
) -> Result<(), GitError> {
    if let ActionTarget::Gone(_) = action.target {
        return Ok(());
    }
    let (repo, path) = (&action.repo, action.workspace_path.as_str());
    let pathspecs = discard_pathspecs(action, &changes)?;
    changes.retain(|change| change.entry.area != GitChangeArea::Staged);
    // libgit2 opens a submodule by text, so one without an exact text is left.
    let (changes, left) = action.split_unreachable(changes, |change| {
        has_platform_path(change)
            && (change.entry.submodule.is_none()
                || std::str::from_utf8(&action.repo_path(&change.path)).is_ok())
    })?;

    let mut skipped_submodules = HashSet::new();
    for change in changes.iter().filter(|change| {
        change.entry.area == GitChangeArea::Unstaged
            && change
                .entry
                .submodule
                .as_ref()
                .is_some_and(|status| status.commit_changed && status.inspectable)
    }) {
        let discarded = git_diff_impl::discard_submodule_gitlink(
            repo,
            path,
            &change.entry.path,
            !reject_dirty_submodules,
        )?;
        if !discarded {
            skipped_submodules.insert(change.path.as_slice());
        }
    }

    let is_restored = |change: &ExactChange| {
        change.entry.area == GitChangeArea::Unstaged
            && is_parent_discardable(&change.entry)
            && !skipped_submodules.contains(change.path.as_slice())
    };
    if changes.iter().any(is_restored) {
        let mut checkout = CheckoutBuilder::new();
        checkout.force();
        let has_non_discardable_submodule = !left.is_empty()
            || !skipped_submodules.is_empty()
            || changes.iter().any(|change| {
                change.entry.area == GitChangeArea::Unstaged
                    && change.entry.submodule.is_some()
                    && !is_parent_discardable(&change.entry)
            });
        if has_non_discardable_submodule {
            checkout.disable_pathspec_match(true);
            for change in changes.iter().filter(|change| is_restored(change)) {
                for name in change.old_path.iter().chain([&change.path]) {
                    checkout.path(action.repo_path(name));
                }
            }
        } else if pathspecs != [b"."] {
            checkout.disable_pathspec_match(true);
            for pathspec in pathspecs {
                checkout.path(pathspec);
            }
        }
        repo.checkout_index(None, Some(&mut checkout))
            .map_err(GitError::from_git2)?;
    }

    for change in changes.iter().filter(|change| {
        change.entry.area == GitChangeArea::Untracked
            || (change.entry.area == GitChangeArea::Unstaged
                && change.entry.status == GitChangeStatus::Renamed
                && change.old_path.as_ref() != Some(&change.path))
    }) {
        delete_workspace_relative_path(path, git_path(&change.path)?)?;
    }

    finish(&left)
}

fn discard_pathspecs(
    action: &ScopedAction,
    changes: &[ExactChange],
) -> Result<Vec<Vec<u8>>, GitError> {
    match &action.target {
        // The panel sends one request for both names of such a rename.
        ActionTarget::Named(name) if name.looked_up => Ok(changes
            .iter()
            .filter_map(|change| Some([change.old_path.as_ref()?, &change.path]))
            .filter(|names| names.contains(&&name.path))
            .flatten()
            .map(|path| action.repo_path(path))
            .chain([name.repo_path.clone()])
            .collect()),
        _ => Ok(vec![scoped_pathspec(
            &action.repo,
            &action.workspace_path,
            action.file_path.as_deref(),
        )?]),
    }
}

fn stage_changes(action: &ScopedAction, mut changes: Vec<ExactChange>) -> Result<(), GitError> {
    if let ActionTarget::Gone(name) = &action.target {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            format!("\"{name}\" is no longer there. Refresh the changes and try again."),
        ));
    }
    changes.retain(|change| {
        change.entry.area != GitChangeArea::Staged && !is_submodule_worktree_only(&change.entry)
    });
    let (changes, left) = action.split_unreachable(changes, has_platform_path)?;
    let repo = &action.repo;
    if !changes.is_empty() {
        workspace_repo_relative_path(repo, &action.workspace_path)?;
    }
    let mut index = repo.index().map_err(GitError::from_git2)?;
    for change in &changes {
        if let Some(old_path) = &change.old_path {
            let old_path = action.repo_path(old_path);
            remove_index_path_if_present(&mut index, git_path(&old_path)?)?;
        }
        let repo_path = action.repo_path(&change.path);
        let path = git_path(&repo_path)?;
        if change.entry.status == GitChangeStatus::Deleted || !repo_workdir_path_exists(repo, path)?
        {
            remove_index_path_if_present(&mut index, path)?;
        } else {
            index.add_path(path).map_err(GitError::from_git2)?;
        }
    }
    index.write().map_err(GitError::from_git2)?;
    finish(&left)
}

fn has_platform_path(change: &ExactChange) -> bool {
    change
        .old_path
        .iter()
        .chain([&change.path])
        .all(|path| git_path(path).is_ok())
}

fn is_parent_discardable(entry: &GitChangeEntry) -> bool {
    entry
        .submodule
        .as_ref()
        .is_none_or(|status| status.commit_changed && status.inspectable)
}

fn unstage_changes(action: &ScopedAction, mut changes: Vec<ExactChange>) -> Result<(), GitError> {
    changes.retain(|change| change.entry.area == GitChangeArea::Staged);
    let (changes, left) = action.split_unreachable(changes, has_platform_path)?;
    let mut paths = changes
        .iter()
        .flat_map(|change| change.old_path.iter().chain([&change.path]))
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        return finish(&left);
    }

    let repo = &action.repo;
    workspace_repo_relative_path(repo, &action.workspace_path)?;
    let mut index = repo.index().map_err(GitError::from_git2)?;
    let head = repo
        .head()
        .ok()
        .and_then(|head| head.peel(ObjectType::Commit).ok());
    let head_index = if let Some(head) = head.as_ref() {
        let commit = head
            .as_commit()
            .ok_or_else(|| GitError::new(GitErrorKind::Internal, "HEAD is not a commit"))?;
        let tree = commit.tree().map_err(GitError::from_git2)?;
        let mut head_index = Index::new().map_err(GitError::from_git2)?;
        head_index.read_tree(&tree).map_err(GitError::from_git2)?;
        Some(head_index)
    } else {
        None
    };

    for path in paths {
        let repo_path = action.repo_path(path);
        let path = git_path(&repo_path)?;
        if let Some(head_index) = head_index.as_ref() {
            if let Some(head_entry) = head_index.get_path(path, 0) {
                index.add(&head_entry).map_err(GitError::from_git2)?;
            } else {
                remove_index_path_if_present(&mut index, path)?;
            }
        } else {
            remove_index_path_if_present(&mut index, path)?;
        }
    }
    index.write().map_err(GitError::from_git2)?;
    finish(&left)
}

fn remove_index_path_if_present(index: &mut Index, path: &Path) -> Result<(), GitError> {
    if index.get_path(path, 0).is_some() {
        index.remove_path(path).map_err(GitError::from_git2)?;
    }
    Ok(())
}

fn repo_workdir_path_exists(repo: &Repository, path: &Path) -> Result<bool, GitError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, "bare repository"))?;
    Ok(workdir.join(path).exists())
}

fn delete_workspace_relative_path(workspace_path: &str, relative: &Path) -> Result<(), GitError> {
    let root = std::fs::canonicalize(workspace_path).map_err(GitError::from_io)?;
    let path = root.join(relative_path(relative)?);
    if !path.starts_with(&root) {
        return Err(GitError::new(
            GitErrorKind::Internal,
            relative.to_string_lossy(),
        ));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(GitError::from_io(error)),
    };
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        std::fs::remove_dir_all(&path).map_err(GitError::from_io)
    } else {
        std::fs::remove_file(&path).map_err(GitError::from_io)
    }
}
