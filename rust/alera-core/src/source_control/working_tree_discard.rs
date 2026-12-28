//! Discard: files go back to their staged content, and new files are removed.

use std::collections::{BTreeMap, BTreeSet};

use super::git_diff_impl::git_exact_changes::ExactChange;
use super::git_diff_impl::git_submodule_move::SubmoduleMove;
use super::working_tree_aside::{leads_to_another_file, reject_locked_index, FilesAside};
use super::working_tree_left::{quoted, LeftChange, LeftReason};
use super::working_tree_named_path::ActionTarget;
use super::working_tree_occupied::{folders_above, is_occupied_on_disk, shares_place};
use super::working_tree_removal::{check_file_name, remove_workspace_file};
use super::working_tree_stage::{finish, ScopedAction};
use super::*;

pub(super) fn discard_changes(
    action: &ScopedAction,
    changes: Vec<ExactChange>,
    reject_dirty_submodules: bool,
) -> Result<(), GitError> {
    if let ActionTarget::Gone(_) = action.target {
        return Ok(());
    }
    let changes = named_changes(&action.target, changes)?;
    let (changes, left) = split_off_kept(action, changes)?;
    if changes.is_empty() {
        return Ok(());
    }
    DiscardPlan::new(action, &changes, reject_dirty_submodules)?.run(action)?;
    finish(&left, "Discard")
}

/// What the request names. The name of a file stands for that file only, and a
/// folder for the files listed in it.
fn named_changes(
    target: &ActionTarget,
    mut changes: Vec<ExactChange>,
) -> Result<Vec<ExactChange>, GitError> {
    let is_staged = |change: &ExactChange| change.entry.area == GitChangeArea::Staged;
    if let ActionTarget::Named(name) = target {
        let is_named = |change: &ExactChange| {
            change.path == name.path || change.old_path.as_ref() == Some(&name.path)
        };
        if changes.iter().any(is_named) {
            let has_more = !changes.iter().all(is_staged);
            changes.retain(is_named);
            if has_more && changes.iter().all(is_staged) {
                return Err(GitError::new(
                    GitErrorKind::Conflict,
                    "This is the name of a staged file and of a folder. Nothing was discarded. Choose the files in the folder one by one.",
                ));
            }
        }
        for change in &mut changes {
            if is_named(change) || path_is_in_scope(&change.path, &name.path) {
                continue;
            }
            // The file was moved out of the folder: its old name comes back, and
            // the new one is a file of another folder.
            if let Some(old_path) = change.old_path.take() {
                change.path = old_path;
                change.entry.path = change.entry.old_path.take().unwrap_or_default();
                change.entry.status = GitChangeStatus::Deleted;
            }
        }
    }
    changes.retain(|change| !is_staged(change));
    Ok(changes)
}

/// Splits off the changes that cannot be discarded without touching a file they
/// do not name.
fn split_off_kept(
    action: &ScopedAction,
    changes: Vec<ExactChange>,
) -> Result<(Vec<ExactChange>, Vec<LeftChange>), GitError> {
    let repo = &action.repo;
    let case_names = action.case_names(&changes)?;
    let workdir = repo.workdir().map(Path::to_path_buf).unwrap_or_default();
    let head = repo.head().ok().and_then(|head| head.peel_to_tree().ok());
    let index = &repo.index().map_err(GitError::from_git2)?;
    let holds_a_file =
        |name: &[u8]| git_path(name).is_ok_and(|name| is_file_at(&workdir.join(name)));
    // A link in the place of a folder leads elsewhere.
    let is_in_its_folder = |name: &[u8]| !folders_above(name).any(holds_a_file);
    let is_not_written = |name: &[u8]| {
        let is_written_over = is_in_its_folder(name)
            && holds_a_file(name)
            && git_path(name).is_ok_and(|name| !leads_to_another_file(&workdir.join(name)));
        has_other_kind(head.as_ref(), index, name, is_written_over)
    };
    let reason_to_keep = |change: &ExactChange, removed: &HashSet<Vec<u8>>| {
        let name = action.repo_path(&change.path);
        let is_folder = || {
            let path = git_path(&name).map(|name| workdir.join(name));
            path.is_ok_and(|path| {
                std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
            })
        };
        if is_removed_by_discard(change) && is_folder() {
            // Git lists a folder only when it is another repository.
            return Some(LeftReason::Repository);
        }
        let is_submodule = change.entry.submodule.is_some();
        if !is_submodule && is_tracked(index, &name) && is_not_written(&name) {
            return Some(LeftReason::CommittedKind);
        }
        if change.entry.area == GitChangeArea::Unstaged
            && change.entry.status == GitChangeStatus::Renamed
            && change.old_path.is_none()
        {
            return Some(LeftReason::MovedIn);
        }
        if change.entry.area == GitChangeArea::Untracked {
            // Removing uses the exact name, so only a tracked file is in danger.
            let is_exact = check_file_name(&name).is_ok()
                && git_path(&name).is_ok()
                && !case_names.may_be_tracked(&name);
            return (!is_exact).then_some(LeftReason::OtherFile);
        }
        if !action.is_reachable(change, &case_names) {
            return Some(LeftReason::OtherFile);
        }
        if is_submodule {
            // A submodule is opened by its text, so one that has another is left.
            let is_exact = action.paths.to_repo_path(&change.entry.path).as_bytes() == name;
            return (!is_exact).then_some(LeftReason::OtherFile);
        }
        let restored = action.repo_path(change.old_path.as_ref().unwrap_or(&change.path));
        if is_not_written(&restored) {
            return Some(LeftReason::CommittedKind);
        }
        let is_free = action.repo_names(change).iter().all(|name| {
            is_occupied_on_disk(&workdir, name, removed).is_ok_and(|occupied| !occupied)
        });
        // Git lists a replaced file as a deleted and a new one, and the request
        // may name only the first.
        let is_missing =
            change.entry.status == GitChangeStatus::Deleted || is_removed_by_discard(change);
        let is_taken = is_missing
            && !removed.contains(&restored)
            && is_in_its_folder(&restored)
            && holds_a_file(&restored);
        (!is_free || is_taken).then_some(LeftReason::Occupied)
    };
    // A file that is kept also keeps its place, so nothing can come back there.
    let mut removed = action.own_names(&changes);
    loop {
        let still_removed = changes
            .iter()
            .filter(|change| is_removed_by_discard(change))
            .filter(|change| reason_to_keep(change, &removed).is_none())
            .map(|change| action.repo_path(&change.path))
            .collect::<HashSet<_>>();
        if still_removed == removed {
            break;
        }
        removed = still_removed;
    }
    action.split_unreachable(changes, "Discard", |change| {
        reason_to_keep(change, &removed)
    })
}

/// Why a discard may replace or remove what a path holds.
#[derive(Clone, Copy, PartialEq)]
enum Planned {
    /// The path holds nothing, so its staged content comes back over no other.
    BringBack,
    /// The request names this file, so its edits give way to the staged content.
    Restore,
    /// The request names this file, and Git has no content to give it back.
    Remove,
}

/// Every path that a discard replaces or removes, written down before its first
/// change. A path that is not in it keeps what it holds.
#[derive(Default)]
struct DiscardPlan {
    /// By the name in the workspace.
    paths: BTreeMap<Vec<u8>, Planned>,
    submodules: Vec<SubmoduleMove>,
}

impl DiscardPlan {
    /// Everything that can refuse the action is checked here.
    fn new(
        action: &ScopedAction,
        changes: &[ExactChange],
        reject_dirty_submodules: bool,
    ) -> Result<Self, GitError> {
        reject_locked_index(&action.repo)?;
        let index = action.repo.index().map_err(GitError::from_git2)?;
        let mut plan = Self::default();
        for change in changes {
            if is_removed_by_discard(change) {
                // What takes the place of a tracked file gives it back.
                let planned = match is_tracked(&index, &action.repo_path(&change.path)) {
                    true => Planned::Restore,
                    false => Planned::Remove,
                };
                plan.add(&change.path, planned);
                if let Some(old_path) = &change.old_path {
                    plan.add(old_path, Planned::BringBack);
                }
                continue;
            }
            if let Some(submodule) = &change.entry.submodule {
                if !submodule.commit_changed || !submodule.inspectable {
                    continue;
                }
                let prepared = git_diff_impl::prepare_submodule_discard(
                    &action.repo,
                    &action.workspace_path,
                    &change.entry.path,
                    !reject_dirty_submodules,
                )?;
                let Some(submodule_move) = prepared else {
                    continue;
                };
                plan.submodules.push(submodule_move);
            }
            let planned = match change.entry.status {
                GitChangeStatus::Deleted => Planned::BringBack,
                _ => Planned::Restore,
            };
            plan.add(&change.path, planned);
        }
        Ok(plan)
    }

    /// A file that is removed and comes back is one that gets its content back.
    fn add(&mut self, name: &[u8], planned: Planned) {
        let planned = match self.paths.get(name) {
            Some(other) if *other != planned => Planned::Restore,
            _ => planned,
        };
        self.paths.insert(name.to_vec(), planned);
    }

    /// A path that holds nothing by the plan holds nothing on the disk, once
    /// everything in its way is aside.
    fn reject_taken_places(&self, action: &ScopedAction) -> Result<(), GitError> {
        for (name, planned) in &self.paths {
            if *planned == Planned::BringBack && is_file_at(&place_of(action, name)?) {
                let name = String::from_utf8_lossy(name);
                return Err(GitError::new(
                    GitErrorKind::Conflict,
                    format!("Nothing was discarded, because a new file took the place of \"{name}\". Move that file first, then discard again."),
                ));
            }
        }
        Ok(())
    }

    /// The only place where a discard changes the disk.
    fn run(self, action: &ScopedAction) -> Result<(), GitError> {
        let (repo, path) = (&action.repo, action.workspace_path.as_str());
        let (removed, restored) = self
            .paths
            .iter()
            .partition::<Vec<_>, _>(|(_, planned)| **planned == Planned::Remove);
        let written = restored
            .iter()
            .map(|(name, _)| (*name).clone())
            .collect::<BTreeSet<_>>();
        // Only what stands where the checkout writes goes before it, and it can
        // come back. The rest is removed after nothing else can fail.
        let (in_the_way, others) = removed
            .into_iter()
            .map(|(name, _)| name.as_slice())
            .partition::<Vec<_>, _>(|name| shares_place(&written, name));
        // A checkout writes into what stands at a path, so an entry that leads to
        // another file goes aside as well.
        let mut leading_away = Vec::new();
        for (name, planned) in &restored {
            if **planned == Planned::Restore && leads_to_another_file(&place_of(action, name)?) {
                leading_away.push(name.as_slice());
            }
        }
        let aside = FilesAside::move_from(repo, path, in_the_way, leading_away)?;
        let result = self
            .reject_taken_places(action)
            .and_then(|()| self.submodules.iter().try_for_each(|item| item.run()))
            .and_then(|()| restore(action, &restored));
        if let Err(error) = result {
            return Err(aside.put_back(error));
        }
        aside.delete()?;

        let mut not_removed = Vec::new();
        for name in others {
            if let Err(error) = remove_workspace_file(path, name) {
                let name = String::from_utf8_lossy(name);
                not_removed.push(format!("\"{name}\" ({})", error.context));
            }
        }
        if not_removed.is_empty() {
            return Ok(());
        }
        Err(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The changes were discarded, but these files could not be removed: {}.",
                not_removed.join(", ")
            ),
        ))
    }
}

/// Gives [restored] their staged content back and touches no other path.
fn restore(action: &ScopedAction, restored: &[(&Vec<u8>, &Planned)]) -> Result<(), GitError> {
    if restored.is_empty() {
        return Ok(());
    }
    let names = restored
        .iter()
        .map(|(name, _)| action.repo_path(name))
        .collect();
    let mut checkout = CheckoutBuilder::new();
    checkout.force();
    restrict_checkout(&mut checkout, names)?;
    action
        .repo
        .checkout_index(None, Some(&mut checkout))
        .map_err(GitError::from_git2)?;
    confirm_restored(action, restored)
}

/// Nothing that was set aside is given up before its replacement is there: a
/// checkout can leave a path empty without an error.
fn confirm_restored(
    action: &ScopedAction,
    restored: &[(&Vec<u8>, &Planned)],
) -> Result<(), GitError> {
    let index = action.repo.index().map_err(GitError::from_git2)?;
    let mut missing = Vec::new();
    for (name, _) in restored {
        let entry = index.get_path(git_path(&action.repo_path(name))?, 0);
        let Some(entry) = entry.filter(|entry| kind_of(entry.mode) != SUBMODULE) else {
            continue;
        };
        let place = place_of(action, name)?;
        if is_file_at(&place) {
            // The content is back. A disk without modes, or a file of another
            // owner, does not take one, and that is no reason to undo anything.
            let _ = restore_mode(&action.repo, &place, entry.mode);
        } else {
            missing.push(String::from_utf8_lossy(name));
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Git did not write the staged content of {}. What was there is back.",
            quoted(&missing)
        ),
    ))
}

const SUBMODULE: u32 = 0o160000;

/// A file, a link, a folder or a submodule. Executable or not is the same kind.
fn kind_of(mode: u32) -> u32 {
    mode & 0o170000
}

/// Whether the index has a file or a link with exactly this name. The lookup of
/// libgit2 also answers with a name in other case when Git ignores case, and a
/// submodule does not come back through a checkout.
fn is_tracked(index: &Index, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| index.get_path(name, 0));
    matches!(entry, Ok(Some(entry)) if entry.path == name && kind_of(entry.mode) != SUBMODULE)
}

/// Whether the last commit has something else than the index at [name], so that
/// a checkout does not write the staged content: never where it was a folder,
/// and otherwise only over what stands there.
fn has_other_kind(
    head: Option<&git2::Tree<'_>>,
    index: &Index,
    name: &[u8],
    is_written_over: bool,
) -> bool {
    let Ok(path) = git_path(name) else {
        return false;
    };
    let committed = head.and_then(|head| head.get_path(path).ok());
    let staged = index.get_path(path, 0);
    let (Some(committed), Some(staged)) = (committed, staged) else {
        return false;
    };
    let is_folder = committed.kind() == Some(ObjectType::Tree);
    let committed = committed.filemode() as u32;
    is_folder || (kind_of(committed) != kind_of(staged.mode) && !is_written_over)
}

/// A checkout that writes into a file leaves its mode.
#[cfg(unix)]
fn restore_mode(repo: &Repository, path: &Path, mode: u32) -> Result<(), GitError> {
    use std::os::unix::fs::PermissionsExt;

    let config = repo.config().map_err(GitError::from_git2)?;
    let metadata = std::fs::symlink_metadata(path).map_err(GitError::from_io)?;
    if !metadata.is_file() || !config.get_bool("core.filemode").unwrap_or(true) {
        return Ok(());
    }
    let current = metadata.permissions().mode();
    let wanted = match mode & 0o111 {
        0 => current & !0o111,
        _ => current | ((current & 0o444) >> 2),
    };
    if wanted == current {
        return Ok(());
    }
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(wanted))
        .map_err(GitError::from_io)
}

#[cfg(not(unix))]
fn restore_mode(_: &Repository, _: &Path, _: u32) -> Result<(), GitError> {
    Ok(())
}

fn is_file_at(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| !metadata.is_dir())
}

fn place_of(action: &ScopedAction, name: &[u8]) -> Result<PathBuf, GitError> {
    let workdir = action.repo.workdir().unwrap_or_else(|| Path::new(""));
    Ok(workdir.join(git_path(&action.repo_path(name))?))
}

/// Whether discarding [change] removes the file at its path. A renamed file goes
/// back to its old name.
fn is_removed_by_discard(change: &ExactChange) -> bool {
    change.entry.area == GitChangeArea::Untracked
        || (change.entry.area == GitChangeArea::Unstaged
            && change.entry.status == GitChangeStatus::Renamed
            && change.old_path.as_ref() != Some(&change.path))
}

/// Limits a checkout to [paths]. Without any it would restore the whole work
/// tree, so an empty list is an error.
pub(super) fn restrict_checkout(
    checkout: &mut CheckoutBuilder<'_>,
    paths: Vec<Vec<u8>>,
) -> Result<(), GitError> {
    if paths.is_empty() {
        return check_file_name(b"");
    }
    checkout.disable_pathspec_match(true);
    let has_backslash = paths.iter().any(|path| path.contains(&b'\\'));
    for path in paths {
        check_file_name(&path)?;
        checkout.path(path);
    }
    if has_backslash {
        // libgit2 first walks only the common prefix of the paths and reads a
        // backslash in it as an escape. `.git` is never checked out, and with it
        // there is no common prefix.
        checkout.path(".git");
    }
    Ok(())
}
