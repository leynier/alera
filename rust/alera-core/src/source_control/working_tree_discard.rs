//! Discard: files go back to their staged content, and new files are removed.

use std::collections::BTreeSet;

use super::git_diff_impl::git_exact_changes::ExactChange;
use super::working_tree_aside::{reject_locked_index, FilesAside};
use super::working_tree_left::LeftReason;
use super::working_tree_named_path::ActionTarget;
use super::working_tree_occupied::{is_occupied_on_disk, shares_place};
use super::working_tree_removal::{check_file_name, remove_workspace_file};
use super::working_tree_stage::{finish, ScopedAction};
use super::*;

pub(super) fn discard_changes(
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
    let case_names = action.case_names(&changes)?;
    let own = action.own_names(&changes);
    let workdir = repo.workdir().map(Path::to_path_buf).unwrap_or_default();
    let (changes, left) = action.split_unreachable(changes, "Discard", |change| {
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
        let is_exact = if change.entry.area == GitChangeArea::Untracked {
            // Removing uses the exact name, so only a tracked file is in danger.
            check_file_name(&name).is_ok()
                && git_path(&name).is_ok()
                && !case_names.may_be_tracked(&name)
        } else if !action.is_reachable(change, &case_names) {
            false
        } else if change.entry.submodule.is_some() {
            // A submodule is opened by its text, so one that has another is left.
            action.paths.to_repo_path(&change.entry.path).as_bytes() == name
        } else {
            action.repo_names(change).iter().all(|name| {
                is_occupied_on_disk(&workdir, name, &own).is_ok_and(|occupied| !occupied)
            })
        };
        (!is_exact).then_some(LeftReason::OtherFile)
    })?;
    if changes.is_empty() {
        return Ok(());
    }

    // Everything that can refuse the action comes before its first change.
    reject_locked_index(repo)?;
    let mut submodule_moves = Vec::new();
    let mut skipped_submodules = HashSet::new();
    for change in changes.iter().filter(|change| {
        change.entry.area == GitChangeArea::Unstaged
            && change
                .entry
                .submodule
                .as_ref()
                .is_some_and(|status| status.commit_changed && status.inspectable)
    }) {
        let prepared = git_diff_impl::prepare_submodule_discard(
            repo,
            path,
            &change.entry.path,
            !reject_dirty_submodules,
        )?;
        match prepared {
            Some(submodule_move) => submodule_moves.push(submodule_move),
            None => {
                skipped_submodules.insert(change.path.as_slice());
            }
        }
    }

    let restored = changes
        .iter()
        .filter(|change| {
            change.entry.area == GitChangeArea::Unstaged
                && is_parent_discardable(&change.entry)
                && !skipped_submodules.contains(change.path.as_slice())
        })
        .collect::<Vec<_>>();
    let mut checkout = CheckoutBuilder::new();
    checkout.force();
    if !restored.is_empty() {
        let mut restores_other_files = !left.is_empty()
            || !skipped_submodules.is_empty()
            || changes.iter().any(|change| {
                change.entry.area == GitChangeArea::Unstaged
                    && change.entry.submodule.is_some()
                    && !is_parent_discardable(&change.entry)
            });
        for scope in &pathspecs {
            restores_other_files |= case_names.checkout_leaves(repo, scope)?;
        }
        if restores_other_files {
            let names = restored
                .iter()
                .flat_map(|change| action.repo_names(change))
                .collect::<Vec<_>>();
            restrict_checkout(&mut checkout, names)?;
        } else if pathspecs != [b"."] {
            restrict_checkout(&mut checkout, pathspecs)?;
        }
    }

    // Only what stands where the checkout writes goes before it, and it can come
    // back. The rest is removed after nothing else can fail.
    let written = restored
        .iter()
        .map(|change| change.old_path.as_ref().unwrap_or(&change.path).clone())
        .collect::<BTreeSet<_>>();
    let (in_the_way, others) = changes
        .iter()
        .filter(|change| is_removed_by_discard(change))
        .map(|change| change.path.as_slice())
        .partition::<Vec<_>, _>(|name| shares_place(&written, name));
    let aside = FilesAside::move_from(repo, path, in_the_way)?;
    let mut result = submodule_moves.iter().try_for_each(|item| item.run());
    if result.is_ok() && !restored.is_empty() {
        result = repo
            .checkout_index(None, Some(&mut checkout))
            .map_err(GitError::from_git2);
    }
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
    if !not_removed.is_empty() {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The changes were discarded, but these files could not be removed: {}.",
                not_removed.join(", ")
            ),
        ));
    }
    finish(&left, "Discard")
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
fn restrict_checkout(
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

fn discard_pathspecs(
    action: &ScopedAction,
    changes: &[ExactChange],
) -> Result<Vec<Vec<u8>>, GitError> {
    match &action.target {
        // The panel sends one request for both names of such a rename.
        ActionTarget::Named(name) if name.shown_differently => Ok(changes
            .iter()
            .filter_map(|change| Some([change.old_path.as_ref()?, &change.path]))
            .filter(|names| names.contains(&&name.path))
            .flatten()
            .map(|path| action.repo_path(path))
            .chain([name.repo_path.clone()])
            .collect()),
        ActionTarget::Named(name) => Ok(vec![name.repo_path.clone()]),
        _ => Ok(vec![workspace_repo_relative_path(
            &action.repo,
            &action.workspace_path,
        )?]),
    }
}

fn is_parent_discardable(entry: &GitChangeEntry) -> bool {
    entry
        .submodule
        .as_ref()
        .is_none_or(|status| status.commit_changed && status.inspectable)
}
