//! Pops a stash and drops it only when every file it holds is back, without a
//! conflict.

use git2::{Commit, IndexEntry};

use super::super::transfer_stash::other_programs::{reached, During};
use super::super::transfer_stash::{differences, entries_of, path_text, view_of, Entries};
use super::super::working_tree_case_names::{compares_without_case, without_case};
use super::super::working_tree_discard::restrict_checkout;
use super::super::working_tree_left::quoted;
use super::super::working_tree_occupied::folders_above;
use super::super::working_tree_stash::{drop_stash, position_of, stash_at};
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
    let position = position
        .ok_or_else(|| GitError::new(GitErrorKind::Internal, "The stash was not found."))?;
    reached(During::Placed);
    repo.stash_apply(position, Some(options))
        .map_err(|error| kept(GitError::from_git2(error)))?;
    reached(During::Applied);
    let reader = Repository::open(repo.path()).map_err(GitError::from_git2);
    let reader = reader.map_err(kept)?;
    reject_other_stash(repo, &reader, stash, position)?;
    let missing = missing_files(&reader, stash).map_err(kept)?;
    if !missing.is_empty() {
        return Err(kept(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The stash was applied, but these files of it are not back as it holds them: {}{}",
                quoted(&missing),
                lost_endings(&reader, stash, &missing)
            ),
        )));
    }
    // As Git does it: the stash is the way back while a person resolves them.
    let conflicts = open_conflicts(&reader).map_err(kept)?;
    if !conflicts.is_empty() {
        let next = match position_of(repo, stash)? {
            Some(position) => format!("The stash was kept. When they are resolved, drop it in a terminal with \"git stash drop stash@{{{position}}}\". Its number can change, \"git stash list\" shows it."),
            None => "The stash is not in the list any more, another program dropped it.".to_string(),
        };
        return Err(GitError::new(
            GitErrorKind::Conflict,
            format!(
                "The stash was applied, and these files have conflicts to resolve: {}. {next}",
                quoted(&conflicts)
            ),
        ));
    }
    let dropped = drop_stash(&reader, stash, None);
    if dropped.is_err() && position_of(repo, stash)?.is_none() {
        // Another checkout popped or dropped the same stash in the meantime.
        return Ok(());
    }
    dropped.map_err(|error| {
        let error = GitError::from_git2(error);
        let context = format!(
            "Every file is back, but the stash is still listed: {}",
            error.context
        );
        GitError::new(error.kind, context)
    })
}

/// libgit2 applies a stash by its position. Another checkout can change the list
/// in that instant, and then it applies the one that is at [position] by now.
fn reject_other_stash(
    repo: &mut Repository,
    reader: &Repository,
    stash: Oid,
    position: usize,
) -> Result<(), GitError> {
    let now = stash_at(repo, position as u32)?;
    // The list can also have changed after the right one was applied.
    if now == Some(stash) || is_applied(reader, stash)? {
        return Ok(());
    }
    let other = match now {
        Some(other) if is_applied(reader, other)? => {
            let commit = reader.find_commit(other).map_err(GitError::from_git2)?;
            let title = String::from_utf8_lossy(commit.summary_bytes().unwrap_or_default());
            format!("another one was applied: stash@{{{position}}}, \"{title}\"")
        }
        _ => "another one may have been applied".to_string(),
    };
    let listed = match position_of(repo, stash)? {
        Some(_) => "No stash was dropped",
        None => "This pop dropped no stash, but the one you chose is not in the list any more",
    };
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "The list of stashes changed in the moment of the pop, and {other}. {listed}. Look at the changes before you pop a stash again."
        ),
    ))
}

/// Whether the work tree is as [stash] leaves it, with the files it deletes gone.
fn is_applied(repo: &Repository, stash: Oid) -> Result<bool, GitError> {
    if !missing_files(repo, stash)?.is_empty() {
        return Ok(false);
    }
    let stash = repo.find_commit(stash).map_err(GitError::from_git2)?;
    let base = stash.parent(0).and_then(|commit| commit.tree());
    let kept = entries_of(&stash.tree().map_err(GitError::from_git2)?)?;
    let deleted = entries_of(&base.map_err(GitError::from_git2)?)?;
    let conflicts = open_conflicts(repo)?;
    let root = super::workdir(repo)?;
    let is_there = |name: &Vec<u8>| {
        !conflicts.contains(&String::from_utf8_lossy(name).into_owned())
            && git_path(name).is_ok_and(|name| root.join(name).symlink_metadata().is_ok())
    };
    Ok(!deleted
        .keys()
        .any(|name| !kept.contains_key(name) && is_there(name)))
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
    if !names.is_empty() {
        // Without an answer they count as missing, and the stash stays.
        let written = written_by_git(repo, entries, &names).unwrap_or_default();
        names.retain(|name| !written.contains(name));
    }
    names.extend(converted_binaries(repo, entries)?);
    Ok(names)
}

/// The binary files whose bytes on the disk are not those of [entries]. For Git
/// they can be the same, when the attributes call them text.
fn converted_binaries(repo: &Repository, entries: &[IndexEntry]) -> Result<Vec<Vec<u8>>, GitError> {
    let root = super::workdir(repo)?;
    let odb = repo.odb().map_err(GitError::from_git2)?;
    let mut converted = Vec::new();
    for entry in entries {
        let metadata = root.join(git_path(&entry.path)?).symlink_metadata();
        let Some(metadata) = metadata.ok().filter(|it| it.is_file()) else {
            continue;
        };
        // Git's conversions back to the stored content only take bytes away, so
        // a file that is the same for Git and as long has the same bytes.
        let (size, kind) = odb.read_header(entry.id).map_err(GitError::from_git2)?;
        if kind != ObjectType::Blob || size as u64 == metadata.len() {
            continue;
        }
        if is_binary(&repo.find_blob(entry.id).map_err(GitError::from_git2)?) {
            converted.push(entry.path.clone());
        }
    }
    Ok(converted)
}

/// libgit2 looks only at the first bytes, and Git at the whole file.
fn is_binary(blob: &git2::Blob<'_>) -> bool {
    blob.is_binary() || blob.content().contains(&0)
}

/// Whether the text of [blob] is in [file] and only line endings differ. Any
/// other conversion can write over text that Git does not get back.
fn has_same_text(blob: &git2::Blob<'_>, file: &[u8]) -> bool {
    let is_text = !is_binary(blob) && std::str::from_utf8(blob.content()).is_ok();
    let is_ending =
        |bytes: &[u8], at: usize| bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n');
    let text = |bytes: &[u8]| {
        let kept = (0..bytes.len()).filter(|at| !is_ending(bytes, *at));
        kept.map(|at| bytes[at]).collect::<Vec<_>>()
    };
    is_text && text(blob.content()) == text(file)
}

/// Whether some lines of [text] end with CRLF and others with LF.
fn has_mixed_endings(text: &[u8]) -> bool {
    let all = text.iter().filter(|byte| **byte == b'\n').count();
    let crlf = text.windows(2).filter(|pair| pair == b"\r\n").count();
    crlf != 0 && crlf != all
}

/// What to say about those of [names] whose lines end in two ways in [stash] and
/// in one way on the disk.
fn lost_endings(repo: &Repository, stash: Oid, names: &[String]) -> String {
    let stash = repo.find_commit(stash);
    let parts = stash.iter().flat_map(|stash| {
        let new_files = stash.parent(2).and_then(|commit| commit.tree());
        [stash.tree(), new_files].into_iter().flatten()
    });
    let parts = parts.collect::<Vec<_>>();
    let is_lost = |name: &&String| {
        let entry = parts
            .iter()
            .find_map(|it| it.get_path(Path::new(name)).ok());
        let blob = entry.and_then(|entry| repo.find_blob(entry.id()).ok());
        let is_mixed = blob.is_some_and(|it| !is_binary(&it) && has_mixed_endings(it.content()));
        let found = repo.workdir().and_then(|root| read_file(&root.join(name)));
        is_mixed && found.is_some_and(|found| !has_mixed_endings(&found))
    };
    let lost = names.iter().filter(is_lost).collect::<Vec<_>>();
    match lost.is_empty() {
        true => String::new(),
        false => format!(". In the stash the lines of these files end in two ways, and Git gave all of them the same line ending: {}", quoted(&lost)),
    }
}

fn read_file(path: &Path) -> Option<Vec<u8>> {
    let is_file = path.symlink_metadata().is_ok_and(|it| it.is_file());
    is_file.then(|| std::fs::read(path).ok()).flatten()
}

/// Those of [names] that hold byte for byte what Git writes for [entries] with
/// the attributes of this checkout, and with it the text of the stash. When its
/// lines end in two ways, only the stash knows which line had which.
fn written_by_git(
    repo: &Repository,
    entries: &[IndexEntry],
    names: &BTreeSet<Vec<u8>>,
) -> Result<BTreeSet<Vec<u8>>, GitError> {
    let look = tempfile::Builder::new()
        .prefix("alera-look-")
        .tempdir_in(repo.path())
        .map_err(GitError::from_io)?;
    let files = look.path().join("files");
    std::fs::create_dir(&files).map_err(GitError::from_io)?;
    let index = repo.index().map_err(GitError::from_git2)?;
    let mut expected = index
        .iter()
        .map(|entry| (entry.path.clone(), entry))
        .collect::<Entries>();
    let wanted = entries.iter().filter(|entry| names.contains(&entry.path));
    expected.extend(wanted.map(|entry| (entry.path.clone(), copy_of(entry))));
    let mut checkout = CheckoutBuilder::new();
    checkout.force().update_index(false);
    restrict_checkout(&mut checkout, names.iter().cloned().collect())?;
    view_of(path_text(repo)?, &files, &expected)?
        .checkout_index(None, Some(&mut checkout))
        .map_err(GitError::from_git2)?;
    let root = super::workdir(repo)?;
    let is_same = |name: &&Vec<u8>| {
        let blob = expected.get(*name).map(|entry| repo.find_blob(entry.id));
        let (Ok(name), Some(Ok(blob))) = (git_path(name), blob) else {
            return false;
        };
        let (written, found) = (read_file(&files.join(name)), read_file(&root.join(name)));
        written == found
            && !has_mixed_endings(blob.content())
            && found.is_some_and(|found| has_same_text(&blob, &found))
    };
    Ok(names.iter().filter(is_same).cloned().collect())
}

fn copy_of(entry: &IndexEntry) -> IndexEntry {
    IndexEntry {
        path: entry.path.clone(),
        ..*entry
    }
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

/// What can refuse a pop before its first change. libgit2 passes over a file that
/// Git was told not to look at, and it can remove a new file again.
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
    reject_files_already_back(repo, stash)?;
    prepare_places(repo, &places)
}

/// A pop that was stopped halfway leaves new files of the stash behind.
fn reject_files_already_back(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    let Ok(tree) = stash.parent(2).and_then(|commit| commit.tree()) else {
        return Ok(());
    };
    let root = super::workdir(repo)?;
    let is_taken = |entry: &IndexEntry| {
        git_path(&entry.path).is_ok_and(|name| root.join(name).symlink_metadata().is_ok())
    };
    let new_files = entries_of(&tree)?.into_values().filter(is_taken);
    let new_files = new_files.collect::<Vec<_>>();
    let not_there = names_not_there(repo, &new_files)?;
    let back = new_files
        .iter()
        .filter(|entry| !not_there.contains(&entry.path))
        .map(|entry| String::from_utf8_lossy(&entry.path))
        .collect::<Vec<_>>();
    if back.is_empty() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Nothing was changed, because these new files of the stash are already here with the same content: {}. An earlier pop may have stopped halfway. Compare the other changes with \"git stash show\" in a terminal, or move these files away and pop the stash again.",
            quoted(&back)
        ),
    ))
}

/// libgit2 writes the new files of a stash first. Then it writes and removes the
/// tracked ones, with everything that is at their names by now. So a new file has
/// a place only where no tracked file, and none that the stash changes, has the
/// same name, the name of a folder above it, or a name below it.
/// Names are compared as Git or the disk does it here.
fn reject_new_files_without_place(repo: &Repository, stash: &Commit<'_>) -> Result<(), GitError> {
    let Ok(tree) = stash.parent(2).and_then(|commit| commit.tree()) else {
        return Ok(());
    };
    let mut taken = tracked_names(repo)?;
    let changed = stash.tree().map_err(GitError::from_git2)?;
    taken.extend(entries_of(&changed)?.into_keys());
    let is_without_case = compares_without_case(repo);
    let compared = |name: &[u8]| match is_without_case {
        true => without_case(name),
        false => name.to_vec(),
    };
    let taken = taken.iter().map(|name| compared(name));
    let taken = taken.collect::<HashSet<_>>();
    let folders = taken.iter().flat_map(|name| folders_above(name));
    let folders = folders.collect::<HashSet<_>>();
    let has_no_place = |name: &&Vec<u8>| {
        let name = compared(name);
        taken.contains(&name)
            || folders.contains(name.as_slice())
            || folders_above(&name).any(|folder| taken.contains(folder))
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
