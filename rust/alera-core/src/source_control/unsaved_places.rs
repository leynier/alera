//! Places where Git would replace or remove a file whose content it does not
//! keep: ignored files, other repositories, and untracked files that a stash
//! does not take. Whoever hands such a step to Git asks here before it.

use std::collections::{BTreeSet, HashSet};

use git2::{Commit, Tree};

use super::git_diff_impl::git_exact_changes::exact_changes;
use super::working_tree_aside::keep_other_names;
use super::working_tree_left::quoted;
use super::working_tree_occupied::{folders_above, is_occupied_on_disk};
use super::*;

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
pub(crate) fn prepare_stash(repo: &Repository, includes_untracked: bool) -> Result<(), GitError> {
    let places = check_stash(repo, includes_untracked)?;
    keep_names_of(repo, &places)
}

/// Refuses a stash that would not keep every file it takes from the disk, and
/// returns the places that get the content of the last commit.
pub(crate) fn check_stash(
    repo: &Repository,
    includes_untracked: bool,
) -> Result<BTreeSet<Vec<u8>>, GitError> {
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
    reject(unsaved_places(
        workdir(repo)?,
        &places,
        &tracked_names(repo)?,
    )?)?;
    keep_names_of(repo, &places)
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

/// Whether [tree] has a file called [name]. A submodule keeps its own files.
fn is_file_in(tree: Option<&Tree<'_>>, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| tree.and_then(|tree| tree.get_path(name).ok()));
    matches!(entry, Ok(Some(entry)) if entry.kind() == Some(ObjectType::Blob))
}
