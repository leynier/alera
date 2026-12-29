//! Pops a stash and drops it only when every file it holds is back, without a
//! conflict.

use git2::{Commit, IndexEntry};

use super::super::transfer_stash::{differences, entries_of};
use super::super::working_tree_left::quoted;
use super::super::working_tree_occupied::folders_above;
use super::super::working_tree_stash::drop_stash;
use super::{is_unseen, prepare_places, reject_unseen, tracked_names, written_places};
use crate::source_control::*;

#[cfg(all(test, target_os = "linux"))]
#[path = "stash_pop_tests.rs"]
mod tests;

pub(crate) fn pop_stash(
    repo: &mut Repository,
    stash: Oid,
    options: &mut StashApplyOptions<'_>,
) -> Result<(), GitError> {
    let reader = Repository::open(repo.path()).map_err(GitError::from_git2)?;
    let commit = reader.find_commit(stash).map_err(GitError::from_git2)?;
    prepare_pop(&reader, &commit)?;
    apply_then_drop(repo, stash, options)
}

/// libgit2 can answer that all is well when a file is not back, so its answer
/// does not decide. Whatever happens here, the stash stays until the files of it
/// were found.
pub(super) fn apply_then_drop(
    repo: &mut Repository,
    stash: Oid,
    options: &mut StashApplyOptions<'_>,
) -> Result<(), GitError> {
    let kept = |error: GitError| {
        let context = error.context.trim_end_matches('.');
        GitError::new(error.kind, format!("{context}. The stash was kept."))
    };
    let position = position_of(repo, stash)?;
    repo.stash_apply(position, Some(options))
        .map_err(|error| kept(GitError::from_git2(error)))?;
    let reader = Repository::open(repo.path()).map_err(GitError::from_git2);
    let reader = reader.map_err(kept)?;
    let missing = missing_files(&reader, stash).map_err(kept)?;
    if !missing.is_empty() {
        return Err(kept(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The stash was applied, but these files of it are not back as it holds them: {}",
                quoted(&missing)
            ),
        )));
    }
    // As Git does it: the stash is the way back while a person resolves them.
    let conflicts = open_conflicts(&reader).map_err(kept)?;
    if !conflicts.is_empty() {
        let position = position_of(repo, stash)?;
        return Err(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The stash was applied, and these files have conflicts to resolve: {}. The stash was kept. When they are resolved, drop it in a terminal with \"git stash drop stash@{{{position}}}\". Its number can change, \"git stash list\" shows it.",
                quoted(&conflicts)
            ),
        ));
    }
    drop_stash(&reader, stash, None).map_err(|error| {
        let error = GitError::from_git2(error);
        let context = format!(
            "Every file is back, but the stash is still listed: {}",
            error.context
        );
        GitError::new(error.kind, context)
    })
}

/// Other checkouts share the list, so a position is only good for a moment.
fn position_of(repo: &mut Repository, stash: Oid) -> Result<usize, GitError> {
    let mut position = None;
    repo.stash_foreach(|index, _, oid| {
        if *oid == stash {
            position = Some(index);
        }
        position.is_none()
    })
    .map_err(GitError::from_git2)?;
    position.ok_or_else(|| GitError::new(GitErrorKind::Internal, "The stash was not found."))
}

/// The files of [stash] that are not in the work tree of [repo] after it was
/// applied. A file it deletes has no content to look for.
fn missing_files(repo: &Repository, stash: Oid) -> Result<Vec<String>, GitError> {
    let stash = repo.find_commit(stash).map_err(GitError::from_git2)?;
    let tree = |commit: Result<Commit<'_>, git2::Error>| {
        let tree = commit.map(|commit| commit.tree_id());
        tree.and_then(|tree| repo.find_tree(tree))
            .map_err(GitError::from_git2)
    };
    let head = tree(repo.head().and_then(|head| head.peel_to_commit()))?;
    let changed = stash.tree().map_err(GitError::from_git2)?;
    // Work of others can have changed the same files since. Git merges them, and
    // what it merged is right, even when it is neither side.
    let merged = repo
        .merge_trees(&tree(stash.parent(0))?, &head, &changed, None)
        .map_err(GitError::from_git2)?;
    let committed = entries_of(&head)?;
    let is_change = |entry: &IndexEntry| {
        let is_conflict = entry.flags & (3 << 12) != 0;
        let known = committed.get(&entry.path);
        !is_conflict && known.is_none_or(|it| (it.id, it.mode) != (entry.id, entry.mode))
    };
    let mut missing = names_not_there(repo, &merged.iter().filter(is_change).collect::<Vec<_>>())?;
    if stash.parent_count() > 2 {
        let new_files = entries_of(&tree(stash.parent(2))?)?;
        missing.extend(names_not_there(
            repo,
            &new_files.into_values().collect::<Vec<_>>(),
        )?);
    }
    missing.extend(lost_conflicts(repo, &merged)?);
    let missing = missing.iter().map(|name| String::from_utf8_lossy(name));
    Ok(missing.map(|name| name.into_owned()).collect())
}

/// The files that still have a conflict in the index of [repo].
fn open_conflicts(repo: &Repository) -> Result<Vec<String>, GitError> {
    let index = repo.index().map_err(GitError::from_git2)?;
    let mut names = BTreeSet::new();
    for conflict in index.conflicts().map_err(GitError::from_git2)? {
        let conflict = conflict.map_err(GitError::from_git2)?;
        let sides = [conflict.our, conflict.their, conflict.ancestor];
        names.extend(sides.into_iter().flatten().next().map(|entry| entry.path));
    }
    let names = names.iter().map(|name| String::from_utf8_lossy(name));
    Ok(names.map(|name| name.into_owned()).collect())
}

fn names_not_there(
    repo: &Repository,
    entries: &[IndexEntry],
) -> Result<BTreeSet<Vec<u8>>, GitError> {
    let mut names = differences(repo, entries)?;
    // The filters can read a file otherwise than they wrote it, for example when
    // a line ending was committed against the attributes.
    names.retain(|name| {
        let path = git_path(name).map(|name| repo.workdir().map(|root| root.join(name)));
        let Ok(Some(path)) = path else { return true };
        let is_file = path.symlink_metadata().is_ok_and(|it| it.is_file());
        let content = Oid::hash_file(ObjectType::Blob, &path);
        let is_same = |entry: &IndexEntry| {
            entry.path == *name && content.as_ref().is_ok_and(|id| *id == entry.id)
        };
        !(is_file && entries.iter().any(is_same))
    });
    Ok(names)
}

/// A conflict keeps the version of the stash in the index, where a person can
/// resolve it.
fn lost_conflicts(repo: &Repository, merged: &Index) -> Result<BTreeSet<Vec<u8>>, GitError> {
    let theirs = |index: &Index| {
        let conflicts = index
            .conflicts()?
            .collect::<Result<Vec<_>, git2::Error>>()?;
        let theirs = conflicts.into_iter().filter_map(|conflict| conflict.their);
        Ok::<_, git2::Error>(
            theirs
                .map(|entry| (entry.path, entry.id))
                .collect::<BTreeSet<_>>(),
        )
    };
    let expected = theirs(merged).map_err(GitError::from_git2)?;
    let index = repo.index().map_err(GitError::from_git2)?;
    let recorded = theirs(&index).map_err(GitError::from_git2)?;
    Ok(expected
        .difference(&recorded)
        .map(|(name, _)| name.clone())
        .collect())
}

/// What can refuse a pop before its first change. libgit2 passes over a file that Git was told
/// not to look at, and it can remove a new file again.
fn prepare_pop(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    let conflicts = open_conflicts(repo)?;
    if !conflicts.is_empty() {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "Nothing was changed, because these files still have conflicts: {}. Resolve them before you pop a stash.",
                quoted(&conflicts)
            ),
        ));
    }
    let places = written_places(repo, stash)?;
    let index = repo.index().map_err(GitError::from_git2)?;
    let unseen = index
        .iter()
        .filter(|entry| is_unseen(entry) && places.contains(&entry.path))
        .map(|entry| String::from_utf8_lossy(&entry.path).into_owned())
        .collect::<Vec<_>>();
    reject_unseen(&unseen, "the stash changes them")?;
    reject_new_files_without_place(repo, stash)?;
    prepare_places(repo, &places)
}

/// libgit2 writes the new files of a stash first. Then it writes and removes the
/// tracked ones, with everything that is at their names by now. So a new file has
/// a place only where no tracked file, and none that the stash changes, has the
/// same name, the name of a folder above it, or a name below it.
fn reject_new_files_without_place(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    let Ok(tree) = stash.parent(2).and_then(|commit| commit.tree()) else {
        return Ok(());
    };
    let mut taken = tracked_names(repo)?;
    let changed = stash.tree().map_err(GitError::from_git2)?;
    taken.extend(entries_of(&changed)?.into_keys());
    let folders = taken.iter().flat_map(|name| folders_above(name));
    let folders = folders.collect::<HashSet<_>>();
    let has_no_place = |name: &&Vec<u8>| {
        taken.contains(*name)
            || folders.contains(name.as_slice())
            || folders_above(name).any(|folder| taken.contains(folder))
    };
    let new_files = entries_of(&tree)?;
    let names = new_files.keys().filter(has_no_place);
    let names = names.map(|name| String::from_utf8_lossy(name));
    let names = names.collect::<Vec<_>>();
    if names.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Nothing was changed, because other files or folders have the place of these new files of the stash: {}. Move those away first, or try \"git stash pop\" in a terminal.",
            quoted(&names)
        ),
    ))
}
