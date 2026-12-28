//! Places where Git would replace or remove a file whose content it does not
//! keep: ignored files, other repositories, and untracked files that a stash
//! does not take. Whoever hands such a step to Git asks here before it.

use std::collections::{BTreeSet, HashSet};

use git2::{Commit, IndexEntry, Tree};

use super::git_diff_impl::git_exact_changes::exact_changes;
use super::transfer_stash::{differences, entries_of, holds_nothing};
use super::working_tree_aside::keep_other_names;
use super::working_tree_left::quoted;
use super::working_tree_occupied::{folders_above, is_occupied_on_disk};
use super::*;

#[cfg(all(test, target_os = "linux"))]
#[path = "stash_random_tests.rs"]
mod stash_random_tests;
#[cfg(all(test, target_os = "linux"))]
#[path = "stash_unsaved_files_tests.rs"]
mod stash_unsaved_files_tests;

/// The [names] whose place holds a file that is not in [saved].
pub(super) fn unsaved_places<'a>(
    workdir: &Path,
    names: impl IntoIterator<Item = &'a Vec<u8>>,
    saved: &HashSet<Vec<u8>>,
) -> Result<Vec<String>, GitError> {
    let mut places = Vec::new();
    for name in names {
        let holds_a_file = std::fs::symlink_metadata(workdir.join(git_path(name)?))
            .is_ok_and(|metadata| !metadata.is_dir());
        if (holds_a_file && !saved.contains(name)) || is_occupied_on_disk(workdir, name, saved)? {
            places.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    Ok(places)
}

/// Checks a stash and prepares the disk for it: it refuses where a file would not
/// be kept, and only then gives files with more names a copy of their own.
pub(super) fn prepare_stash(repo: &Repository) -> Result<(), GitError> {
    let places = check_stash(repo, false)?;
    keep_names_of(repo, &places)
}

/// Refuses a stash that would not keep every file it takes from the disk, and
/// returns the places that get the content of the last commit.
pub(crate) fn check_stash(
    repo: &Repository,
    includes_untracked: bool,
) -> Result<BTreeSet<Vec<u8>>, GitError> {
    reject_unseen_edits(repo)?;
    let workdir = workdir(repo)?;
    let head = repo.head().and_then(|head| head.peel_to_tree()).ok();
    let mut saved = tracked_names(repo)?;
    let mut places = BTreeSet::new();
    let index = repo.index().map_err(GitError::from_git2)?;
    let mut replaced = Vec::new();
    for change in exact_changes(repo, &GitPathContext::repository_root(), None)? {
        // Status can also list an untracked file as the new name of a rename.
        let is_new = change.entry.area != GitChangeArea::Staged;
        // A file that was only taken from the index is in no part of a stash that
        // every kind of pop brings back.
        let is_committed = is_file_in(head.as_ref(), &change.path);
        if includes_untracked && is_new && !is_committed && !is_folder(workdir, &change.path) {
            saved.insert(change.path.clone());
        }
        // A staged file and a folder in its place cannot both come back.
        if includes_untracked
            && !is_new
            && is_folder(workdir, &change.path)
            && is_occupied_on_disk(workdir, &change.path, &HashSet::new())?
            && is_staged_file(&index, &change.path)
        {
            replaced.push(change.entry.path);
        }
        // Git no longer knows this folder as a submodule and would empty it.
        if !is_new
            && is_submodule_in(head.as_ref(), &change.path)
            && index.get_path(git_path(&change.path)?, 0).is_none()
            && is_occupied_on_disk(workdir, &change.path, &HashSet::new())?
        {
            replaced.push(String::from_utf8_lossy(&change.path).into_owned());
        }
        let names = change.old_path.into_iter().chain([change.path]);
        places.extend(names.filter(|name| is_file_in(head.as_ref(), name)));
    }
    replaced.extend(unsaved_places(workdir, &places, &saved)?);
    reject(replaced)?;
    reject_links(workdir, head.as_ref(), &places)?;
    Ok(places)
}

/// Other repositories and linked worktrees inside the work tree. Git moves
/// nothing of them.
pub(crate) fn repositories_inside(repo: &Repository) -> Result<Vec<String>, GitError> {
    let workdir = workdir(repo)?;
    Ok(
        exact_changes(repo, &GitPathContext::repository_root(), None)?
            .into_iter()
            .filter(|change| change.entry.area == GitChangeArea::Untracked)
            .filter(|change| is_folder(workdir, &change.path))
            .map(|change| change.entry.path)
            .collect(),
    )
}

/// The same before [stash] is applied: a file that Git does not track is never
/// replaced.
pub(crate) fn prepare_unstash(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    prepare_places(repo, &written_places(repo, stash)?)
}

/// The same before libgit2 pops [stash]. It passes over a file that Git was told
/// not to look at, and it can remove a new file again. Then it drops the stash
/// that holds their content.
pub(crate) fn prepare_pop(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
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

/// libgit2 writes the new files of a stash first. Then it removes each tracked
/// file that the stash deletes, with everything that is at its name by now: the
/// folder that a new file is in, or the new file in the place of its folder.
fn reject_new_files_without_place(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    let Ok(tree) = stash.parent(2).and_then(|commit| commit.tree()) else {
        return Ok(());
    };
    let tracked = tracked_names(repo)?;
    let folders = tracked.iter().flat_map(|name| folders_above(name));
    let folders = folders.collect::<HashSet<_>>();
    let has_no_place = |name: &&Vec<u8>| {
        folders.contains(name.as_slice())
            || folders_above(name).any(|folder| tracked.contains(folder))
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
            "Nothing was changed, because this checkout has files or folders in the place of these new files of the stash: {}. Pop the stash in a terminal with \"git stash pop\".",
            quoted(&names)
        ),
    ))
}

/// What the stash changes on the disk.
fn written_places(repo: &Repository, stash: &Commit<'_>) -> Result<BTreeSet<Vec<u8>>, GitError> {
    let base = stash.parent(0).and_then(|commit| commit.tree());
    let base = base.map_err(GitError::from_git2)?;
    let mut places = BTreeSet::new();
    // The third parent holds the untracked files. The second one, the index, is
    // not written to the disk.
    for (base, tree) in [
        (Some(&base), stash.tree()),
        (None, stash.parent(2).and_then(|it| it.tree())),
    ] {
        let Ok(tree) = tree else { continue };
        let diff = repo
            .diff_tree_to_tree(base, Some(&tree), None)
            .map_err(GitError::from_git2)?;
        let written = diff
            .deltas()
            .filter_map(|delta| delta.new_file().path_bytes().map(<[u8]>::to_vec))
            .filter(|name| is_file_in(Some(&tree), name));
        places.extend(written);
    }
    Ok(places)
}

fn prepare_places(repo: &Repository, places: &BTreeSet<Vec<u8>>) -> Result<(), GitError> {
    let tracked = tracked_names(repo)?;
    reject(unsaved_places(workdir(repo)?, places, &tracked)?)?;
    keep_names_of(repo, places)
}

/// Refuses to move the changes of [source] to [destination] where one of them
/// would replace a file that Git does not track.
pub(crate) fn reject_move_over_unsaved_files(
    source: &Repository,
    destination: &Repository,
) -> Result<(), GitError> {
    let from = workdir(source)?;
    let places = exact_changes(source, &GitPathContext::repository_root(), None)?
        .into_iter()
        .map(|change| change.path)
        .filter(|name| git_path(name).is_ok_and(|name| from.join(name).symlink_metadata().is_ok()))
        .filter(|name| !is_folder(from, name))
        .collect::<BTreeSet<_>>();
    let tracked = tracked_names(destination)?;
    reject(unsaved_places(workdir(destination)?, &places, &tracked)?)
}

pub(super) const ASSUME_UNCHANGED: u16 = 1 << 15;
pub(super) const SKIP_WORKTREE: u16 = 1 << 14;

/// The files that Git was told not to look at and that are not on the disk.
pub(crate) fn left_out_files(repo: &Repository) -> Result<Vec<IndexEntry>, GitError> {
    let workdir = workdir(repo)?;
    let index = repo.index().map_err(GitError::from_git2)?;
    let is_left_out = |entry: &IndexEntry| is_unseen(entry) && holds_nothing(workdir, &entry.path);
    Ok(index.iter().filter(is_left_out).collect())
}

/// Whether [entry] only says that such a file is missing.
pub(crate) fn is_left_out(left_out: &[IndexEntry], entry: &git2::StatusEntry<'_>) -> bool {
    entry.status() == git2::Status::WT_DELETED
        && left_out.iter().any(|it| it.path == entry.path_bytes())
}

/// Whether Git was told not to look at this file.
pub(super) fn is_unseen(entry: &IndexEntry) -> bool {
    entry.flags & ASSUME_UNCHANGED != 0 || entry.flags_extended & SKIP_WORKTREE != 0
}

/// Git can be told not to look at a file. Its edits are in no list of changes, so
/// a step that writes to it would not keep them.
fn reject_unseen_edits(repo: &Repository) -> Result<(), GitError> {
    let index = repo.index().map_err(GitError::from_git2)?;
    let unseen = index.iter().filter(is_unseen).map(|entry| IndexEntry {
        // Without these it is compared with the disk like any other file.
        flags: 0,
        flags_extended: 0,
        mtime: git2::IndexTime::new(0, 0),
        ..entry
    });
    let unseen = unseen.collect::<Vec<_>>();
    if unseen.is_empty() {
        return Ok(());
    }
    let workdir = workdir(repo)?;
    let mut edited = Vec::new();
    for name in differences(repo, &unseen)? {
        // A file that is left out, as in a sparse checkout, has no edits.
        let is_file = std::fs::symlink_metadata(workdir.join(git_path(&name)?))
            .is_ok_and(|metadata| !metadata.is_dir());
        if is_file || is_occupied_on_disk(workdir, &name, &HashSet::new())? {
            edited.push(String::from_utf8_lossy(&name).into_owned());
        }
    }
    reject_unseen(&edited, "they were edited")
}

fn reject_unseen(names: &[String], reason: &str) -> Result<(), GitError> {
    if names.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Nothing was changed, because Git was told not to look at these files and {reason}: {}. Let Git see them first with \"git update-index --no-skip-worktree --no-assume-unchanged\".",
            quoted(names)
        ),
    ))
}

/// Git writes the committed content of a file into what stands at its name.
fn reject_links(
    workdir: &Path,
    head: Option<&Tree<'_>>,
    places: &BTreeSet<Vec<u8>>,
) -> Result<(), GitError> {
    let mut links = Vec::new();
    for name in places {
        let path = git_path(name)?;
        let entry = head.and_then(|head| head.get_path(path).ok());
        let is_committed_link = entry.is_some_and(|entry| entry.filemode() == 0o120000);
        // Git cannot make a folder where a link leads nowhere, and stops halfway.
        let leads_nowhere = |folder: &[u8]| {
            git_path(folder).is_ok_and(|folder| {
                let folder = workdir.join(folder);
                folder.is_symlink() && !folder.exists()
            })
        };
        let is_link = workdir.join(path).is_symlink() && !is_committed_link;
        if is_link || folders_above(name).any(leads_nowhere) {
            links.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    if links.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Nothing was changed, because Git would write through a link in these places: {}. Discard or move the links first.",
            quoted(&links)
        ),
    ))
}

fn keep_names_of(repo: &Repository, places: &BTreeSet<Vec<u8>>) -> Result<(), GitError> {
    let workdir = workdir(repo)?;
    places
        .iter()
        .try_for_each(|name| keep_other_names(repo, &workdir.join(git_path(name)?)))
}

fn reject(places: Vec<String>) -> Result<(), GitError> {
    if places.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Nothing was changed, because Git would not keep files that it ignores or does not know in these places: {}. Move those files first.",
            quoted(&places)
        ),
    ))
}

pub(super) fn workdir(repo: &Repository) -> Result<&Path, GitError> {
    repo.workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, "bare repository"))
}

pub(super) fn tracked_names(repo: &Repository) -> Result<HashSet<Vec<u8>>, GitError> {
    let index = repo.index().map_err(GitError::from_git2)?;
    Ok(index.iter().map(|entry| entry.path).collect())
}

fn is_folder(workdir: &Path, name: &[u8]) -> bool {
    git_path(name).is_ok_and(|name| {
        let metadata = std::fs::symlink_metadata(workdir.join(name));
        metadata.is_ok_and(|metadata| metadata.is_dir())
    })
}

fn is_staged_file(index: &Index, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| index.get_path(name, 0));
    matches!(entry, Ok(Some(entry)) if entry.mode & 0o170000 != 0o160000)
}

fn is_submodule_in(tree: Option<&Tree<'_>>, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| tree.and_then(|tree| tree.get_path(name).ok()));
    matches!(entry, Ok(Some(entry)) if entry.kind() == Some(ObjectType::Commit))
}

/// Whether [tree] has a file called [name]. A submodule keeps its own files.
fn is_file_in(tree: Option<&Tree<'_>>, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| tree.and_then(|tree| tree.get_path(name).ok()));
    matches!(entry, Ok(Some(entry)) if entry.kind() == Some(ObjectType::Blob))
}
