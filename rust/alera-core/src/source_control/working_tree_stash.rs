//! Stash save, pop and listing, scoped to the workspace.

use super::git_diff_impl::git_exact_changes::exact_changes;
use super::unsaved_places::{not_saved, prepare_stash, stash_pop::pop_stash};
use super::working_tree_case_names::{can_confuse_names, diff_names, reject_confused_names};
use super::*;

pub fn git_list_stashes(path: String) -> Result<Vec<GitStashEntry>, GitError> {
    let mut repo = open_repo(&path)?;
    let mut entries = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        entries.push(GitStashEntry {
            index: index as u32,
            reference: format!("stash@{{{index}}}"),
            message: message.to_string(),
            oid: oid.to_string(),
        });
        true
    })
    .map_err(GitError::from_git2)?;
    Ok(entries)
}

pub fn git_stash(path: String) -> Result<(), GitError> {
    let mut repo = open_repo(&path)?;
    let signature = Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
    let mut options = StashSaveOptions::new(signature);
    options.flags(Some(git2::StashFlags::DEFAULT));
    reject_unsafe_tracked_changes(&repo, &path)?;
    prepare_stash(&repo)?;
    let newest = stash_at(&mut repo, 0)?;
    let Err(error) = repo.stash_save_ext(Some(&mut options)) else {
        return Ok(());
    };
    // libgit2 saves the stash first, and only then it changes the files.
    if stash_at(&mut repo, 0)? != newest {
        let error = GitError::from_git2(error);
        let context = format!(
            "The changes were saved as the newest stash, but Git could not take all of them out of the files: {}. Compare the files with the stash before you go on.",
            error.context.trim_end_matches('.')
        );
        return Err(GitError::new(error.kind, context));
    }
    let nothing = || GitError::new(GitErrorKind::NothingToCommit, "nothing to stash");
    Err(not_saved(&repo, error).unwrap_or_else(nothing))
}

/// Pops the stash [stash_oid] wherever it is in the list by now, because every
/// checkout of the repository can change the list after a person saw it. A caller
/// that does not know the commit gets the stash that is at [stash_index].
pub fn git_stash_pop(
    path: String,
    stash_index: u32,
    stash_oid: Option<String>,
) -> Result<(), GitError> {
    let mut repo = open_repo(&path)?;
    let stash = chosen_stash(&mut repo, stash_index, stash_oid.as_deref())?;
    reject_unsafe_stash_pop(&repo, &path, stash)?;
    pop_stash(&mut repo, stash, &mut StashApplyOptions::new())
}

fn chosen_stash(
    repo: &mut Repository,
    stash_index: u32,
    stash_oid: Option<&str>,
) -> Result<Oid, GitError> {
    let Some(stash_oid) = stash_oid else {
        return stash_at(repo, stash_index)?
            .ok_or_else(|| GitError::new(GitErrorKind::Internal, "The stash was not found."));
    };
    let stash = Oid::from_str(stash_oid).ok();
    match stash.filter(|stash| position_of(repo, *stash).is_ok_and(|it| it.is_some())) {
        Some(stash) => Ok(stash),
        None => Err(GitError::new(
            GitErrorKind::Conflict,
            "Nothing was changed, because this stash is not in the list any more. Choose a stash again.",
        )),
    }
}

/// A stash takes every tracked change of the repository, so each has to belong
/// to the workspace and be a file Git cannot take for another one.
fn reject_unsafe_tracked_changes(repo: &Repository, workspace_path: &str) -> Result<(), GitError> {
    let scope = workspace_repo_relative_path(repo, workspace_path)?;
    let can_confuse_names = can_confuse_names(repo)?;
    if scope == b"." && !can_confuse_names {
        return Ok(());
    }
    let groups = exact_changes(repo, &GitPathContext::repository_root(), None)?
        .into_iter()
        .filter(|change| change.entry.area != GitChangeArea::Untracked)
        .map(|change| change.old_path.into_iter().chain([change.path]).collect())
        .collect::<Vec<Vec<_>>>();
    reject_names_out_of_scope(&groups, &scope, "tracked change outside workspace")?;
    reject_confused_names(repo, &groups)
}

fn reject_unsafe_stash_pop(
    repo: &Repository,
    workspace_path: &str,
    stash: Oid,
) -> Result<(), GitError> {
    let scope = workspace_repo_relative_path(repo, workspace_path)?;
    let stash = repo.find_commit(stash).map_err(GitError::from_git2)?;
    let tree = stash.tree().map_err(GitError::from_git2)?;
    let head = stash.parent(0).map_err(GitError::from_git2)?;
    let head_tree = head.tree().map_err(GitError::from_git2)?;
    let mut parts = vec![(Some(&head_tree), tree, "stash change outside workspace")];
    // The second parent holds the index and the third the untracked files.
    for (parent, base, context) in [
        (1, Some(&head_tree), "stash index change outside workspace"),
        (2, None, "stash untracked change outside workspace"),
    ] {
        if stash.parent_count() > parent {
            let commit = stash.parent(parent).map_err(GitError::from_git2)?;
            parts.push((base, commit.tree().map_err(GitError::from_git2)?, context));
        }
    }
    let mut groups = Vec::new();
    for (base, tree, context) in &parts {
        let diff = repo
            .diff_tree_to_tree(*base, Some(tree), None)
            .map_err(GitError::from_git2)?;
        let names = diff_names(&diff);
        reject_names_out_of_scope(&names, &scope, context)?;
        groups.extend(names);
    }
    reject_confused_names(repo, &groups)
}

fn reject_names_out_of_scope(
    groups: &[Vec<Vec<u8>>],
    scope: &[u8],
    context: &str,
) -> Result<(), GitError> {
    match groups
        .iter()
        .flatten()
        .find(|path| !repo_path_is_in_scope(path, scope))
    {
        Some(path) => Err(GitError::new(
            GitErrorKind::WorkspaceScope,
            format!("{context}: {}", String::from_utf8_lossy(path)),
        )),
        None => Ok(()),
    }
}

/// Other checkouts share the list, so a position is only good for a moment.
pub(super) fn position_of(repo: &mut Repository, stash: Oid) -> Result<Option<usize>, GitError> {
    let mut position = None;
    repo.stash_foreach(|index, _, oid| {
        if *oid == stash {
            position = Some(index);
        }
        position.is_none()
    })
    .map_err(GitError::from_git2)?;
    Ok(position)
}

pub(super) fn stash_at(repo: &mut Repository, stash_index: u32) -> Result<Option<Oid>, GitError> {
    let mut oid = None;
    repo.stash_foreach(|index, _, stash_oid| {
        if index as u32 == stash_index {
            oid = Some(*stash_oid);
            return false;
        }
        true
    })
    .map_err(GitError::from_git2)?;
    Ok(oid)
}

/// Drops one stash by its commit. Other checkouts share the list and can add to
/// it, so it is searched while Git's own lock is held.
pub(super) fn drop_stash(
    repo: &Repository,
    stash: Oid,
    reference: Option<&str>,
) -> Result<(), git2::Error> {
    const LIST: &str = "refs/stash";
    let mut transaction = repo.transaction()?;
    transaction.lock_ref(LIST)?;
    if let Some(reference) = reference {
        transaction.lock_ref(reference)?;
        if repo.find_reference(reference)?.target() == Some(stash) {
            transaction.remove(reference)?;
        }
    }
    let mut log = repo.reflog(LIST)?;
    let position = log.iter().position(|entry| entry.id_new() == stash);
    let position = position.ok_or_else(|| git2::Error::from_str("the stash is not listed"))?;
    log.remove(position, true)?;
    let newest = log.get(0).map(|entry| entry.id_new());
    // Also when nothing is left: the log outlives the reference, and the next
    // stash would bring its entries back.
    transaction.set_reflog(LIST, log)?;
    match newest {
        None => transaction.remove(LIST)?,
        Some(newest) if position == 0 => transaction.set_target(LIST, newest, None, "")?,
        Some(_) => {}
    }
    transaction.commit()
}
