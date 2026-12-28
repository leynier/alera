//! The stash that takes local changes to another checkout. It holds everything
//! Git moves, and the source keeps everything else: ignored files and other
//! repositories stay where they are.

use std::collections::BTreeSet;

use git2::{Commit, StashFlags};

use super::unsaved_places::{prepare_stash, workdir};
use super::working_tree_aside::reject_locked_index;
use super::working_tree_occupied::folders_above;
use super::working_tree_removal::remove_workspace_file;
use super::*;

/// Saves all changes and untracked files and leaves the work tree as it is.
/// `None` when there is nothing to save.
pub(crate) fn save_transfer_stash(
    repo: &mut Repository,
    message: &str,
) -> Result<Option<Oid>, GitError> {
    reject_locked_index(repo)?;
    path_text(repo)?;
    prepare_stash(repo, true)?;
    let signature = Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
    // Without this flag libgit2 also removes a new folder as a whole, with the
    // ignored files and repositories in it.
    let flags = StashFlags::INCLUDE_UNTRACKED | StashFlags::KEEP_ALL;
    match repo.stash_save(&signature, message, Some(flags)) {
        Ok(oid) => Ok(Some(oid)),
        Err(error) if error.code() == ErrorCode::NotFound => Ok(None),
        Err(error) => Err(GitError::from_git2(error)),
    }
}

/// Takes exactly what [stash] holds out of the work tree.
pub(crate) fn clear_stashed_changes(repo: &Repository, stash: Oid) -> Result<(), GitError> {
    let retained = |error: GitError| {
        GitError::new(
            error.kind,
            format!("{}; recovery stash {stash} retained", error.context),
        )
    };
    clear(repo, stash).map_err(retained)
}

fn clear(repo: &Repository, stash: Oid) -> Result<(), GitError> {
    let stash = repo.find_commit(stash).map_err(GitError::from_git2)?;
    let workdir = workdir(repo)?;
    let root = path_text(repo)?;
    for name in untracked_names(&stash)? {
        remove_workspace_file(root, &name)?;
        // Folders that are empty now go too, from the inside out.
        let folders = folders_above(&name).collect::<Vec<_>>();
        for folder in folders.into_iter().rev() {
            if std::fs::remove_dir(workdir.join(git_path(folder)?)).is_err() {
                break;
            }
        }
    }
    let base = stash.parent(0).map_err(GitError::from_git2)?;
    // A saved link in the place of a committed folder can lead to a file that is
    // gone now, and Git cannot make a folder there.
    let mut committed = Index::new().map_err(GitError::from_git2)?;
    committed
        .read_tree(&base.tree().map_err(GitError::from_git2)?)
        .map_err(GitError::from_git2)?;
    let names = committed.iter().map(|it| it.path).collect::<Vec<_>>();
    for folder in names
        .iter()
        .flat_map(|name| folders_above(name))
        .collect::<BTreeSet<_>>()
    {
        if workdir.join(git_path(folder)?).is_symlink() {
            remove_workspace_file(root, folder)?;
        }
    }
    let mut checkout = CheckoutBuilder::new();
    checkout.force();
    repo.checkout_tree(base.as_object(), Some(&mut checkout))
        .map_err(GitError::from_git2)?;
    // The checkout leaves out a file that was only taken from the index.
    let mut index = repo.index().map_err(GitError::from_git2)?;
    index
        .read_tree(&base.tree().map_err(GitError::from_git2)?)
        .and_then(|()| index.write())
        .map_err(GitError::from_git2)
}

fn path_text(repo: &Repository) -> Result<&str, GitError> {
    workdir(repo)?.to_str().ok_or_else(|| {
        GitError::new(
            GitErrorKind::Internal,
            "the checkout path is not valid UTF-8",
        )
    })
}

/// The third parent of a stash holds its untracked files.
fn untracked_names(stash: &Commit<'_>) -> Result<Vec<Vec<u8>>, GitError> {
    let mut names = Vec::new();
    if stash.parent_count() < 3 {
        return Ok(names);
    }
    let tree = stash.parent(2).and_then(|commit| commit.tree());
    let mut index = Index::new().map_err(GitError::from_git2)?;
    index
        .read_tree(&tree.map_err(GitError::from_git2)?)
        .map_err(GitError::from_git2)?;
    names.extend(index.iter().map(|entry| entry.path));
    Ok(names)
}
