//! Stage, unstage and discard for a workspace, including its submodule rules.

use super::git_diff_impl::git_exact_changes::{exact_changes, ExactChange};
use super::user_git::ExternalFilters;
use super::working_tree_case_names::CaseNames;
use super::working_tree_discard::discard_changes;
use super::working_tree_left::{left_error, LeftChange, LeftReason};
use super::working_tree_named_path::ActionTarget;
use super::working_tree_occupied::occupying_entries;
use super::working_tree_removal::check_file_name;
use super::*;

/// A workspace and the part of it one request is about.
pub(super) struct ScopedAction {
    pub(super) repo: Repository,
    pub(super) paths: GitPathContext,
    pub(super) workspace_path: String,
    pub(super) target: ActionTarget,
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
            target,
        })
    }

    fn changes(&self) -> Result<Vec<ExactChange>, GitError> {
        if let ActionTarget::Gone(_) = self.target {
            return Ok(Vec::new());
        }
        let mut changes = exact_changes(&self.repo, &self.paths, self.target.repo_path())?;
        // With `core.ignorecase` libgit2 also answers with names in other case.
        changes.retain(|change| self.target.contains(change));
        Ok(changes)
    }

    pub(super) fn case_names(&self, changes: &[ExactChange]) -> Result<CaseNames, GitError> {
        let names = changes
            .iter()
            .flat_map(|change| self.repo_names(change))
            .collect::<Vec<_>>();
        CaseNames::find(&self.repo, names.iter().map(Vec::as_slice))
    }

    pub(super) fn repo_names(&self, change: &ExactChange) -> Vec<Vec<u8>> {
        change
            .old_path
            .iter()
            .chain([&change.path])
            .map(|name| self.repo_path(name))
            .collect()
    }

    /// The names of every change of this action, which may make room for each
    /// other.
    pub(super) fn own_names(&self, changes: &[ExactChange]) -> HashSet<Vec<u8>> {
        changes
            .iter()
            .flat_map(|change| self.repo_names(change))
            .collect()
    }

    /// Splits off the changes that the index cannot take without mixing them up
    /// with an entry this action does not name.
    fn split_for_index(
        &self,
        changes: Vec<ExactChange>,
        verb: &'static str,
    ) -> Result<(Vec<ExactChange>, Vec<LeftChange>), GitError> {
        let case_names = self.case_names(&changes)?;
        let own = self.own_names(&changes);
        let index = self.repo.index().map_err(GitError::from_git2)?;
        self.split_unreachable(changes, verb, |change| {
            if !self.is_reachable(change, &case_names) {
                return Some(LeftReason::OtherFile);
            }
            let mut first = Vec::new();
            for name in self.repo_names(change) {
                let Ok(entries) = occupying_entries(&index, &name, &own) else {
                    return Some(LeftReason::OtherFile);
                };
                for entry in entries {
                    if entry.mode & 0o170000 == 0o160000 {
                        return Some(LeftReason::OtherFile);
                    }
                    let shown = self.paths.exact_workspace_path(&entry.path);
                    let shown = shown.unwrap_or(&entry.path);
                    first.push(String::from_utf8_lossy(shown).into_owned());
                }
            }
            (!first.is_empty()).then_some(LeftReason::After(first))
        })
    }

    /// Whether the index and a checkout can take the names of [change] for no
    /// other file.
    pub(super) fn is_reachable(&self, change: &ExactChange, case_names: &CaseNames) -> bool {
        let names = self.repo_names(change);
        names
            .iter()
            .all(|name| check_file_name(name).is_ok() && git_path(name).is_ok())
            && !case_names.confuses(&names.iter().map(Vec::as_slice).collect::<Vec<_>>())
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
    pub(super) fn split_unreachable(
        &self,
        changes: Vec<ExactChange>,
        verb: &'static str,
        reason_to_leave: impl Fn(&ExactChange) -> Option<LeftReason>,
    ) -> Result<(Vec<ExactChange>, Vec<LeftChange>), GitError> {
        let mut reached = Vec::new();
        let mut left = Vec::new();
        for change in changes {
            match reason_to_leave(&change) {
                Some(reason) => left.push(LeftChange {
                    name: change.entry.path,
                    reason,
                }),
                None => reached.push(change),
            }
        }
        let nothing_to_do = reached.is_empty();
        if !left.is_empty() && (nothing_to_do || !matches!(self.target, ActionTarget::Everything)) {
            return Err(left_error(&left, verb, false));
        }
        Ok((reached, left))
    }

    pub(super) fn repo_path(&self, workspace_path: &[u8]) -> Vec<u8> {
        self.paths.exact_repo_path(workspace_path)
    }
}

pub(super) fn finish(left: &[LeftChange], verb: &str) -> Result<(), GitError> {
    if left.is_empty() {
        return Ok(());
    }
    Err(left_error(left, verb, true))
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
    // The whole workspace, so that a rename is found by either of its names.
    let mut changes = exact_changes(&action.repo, &action.paths, None)?;
    changes.retain(|change| action.target.contains(change));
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
    let (changes, left) = action.split_for_index(changes, "Stage")?;
    let repo = &action.repo;
    if !changes.is_empty() {
        workspace_repo_relative_path(repo, &action.workspace_path)?;
    }
    let filters = ExternalFilters::new(repo)?;
    let mut filtered = Vec::new();
    for change in &changes {
        let repo_path = action.repo_path(&change.path);
        if filters.applies_to(git_path(&repo_path)?)? {
            filtered.push(repo_path);
        }
    }
    let filtered = filtered.iter().map(Vec::as_slice).collect::<Vec<_>>();
    let filtered = filters.store(&filtered)?;
    let mut index = repo.index().map_err(GitError::from_git2)?;
    // A filter can take long, and other programs stage meanwhile.
    index.read(false).map_err(GitError::from_git2)?;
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
        } else if let Some(entry) = filtered.get(&repo_path) {
            index.add(entry).map_err(GitError::from_git2)?;
        } else {
            index.add_path(path).map_err(GitError::from_git2)?;
        }
    }
    index.write().map_err(GitError::from_git2)?;
    finish(&left, "Stage")
}

fn unstage_changes(action: &ScopedAction, mut changes: Vec<ExactChange>) -> Result<(), GitError> {
    changes.retain(|change| change.entry.area == GitChangeArea::Staged);
    let (changes, left) = action.split_for_index(changes, "Unstage")?;
    let mut paths = changes
        .iter()
        .flat_map(|change| change.old_path.iter().chain([&change.path]))
        .collect::<Vec<_>>();
    paths.sort();
    paths.dedup();
    if paths.is_empty() {
        return finish(&left, "Unstage");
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
    finish(&left, "Unstage")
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
