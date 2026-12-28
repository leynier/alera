//! What stands where an action would put a file. An action never makes room by
//! changing a file that it does not name.

use std::collections::{BTreeSet, HashSet};

use super::*;

/// Every folder above [name].
pub(super) fn folders_above(name: &[u8]) -> impl Iterator<Item = &[u8]> {
    name.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .map(|(end, _)| &name[..end])
}

/// The entries that adding [name] to the index would drop, without [own].
pub(super) fn occupying_entries(
    index: &Index,
    name: &[u8],
    own: &HashSet<Vec<u8>>,
) -> Result<Vec<git2::IndexEntry>, GitError> {
    for folder in folders_above(name) {
        if own.contains(folder) {
            continue;
        }
        if let Some(entry) = index.get_path(git_path(folder)?, 0) {
            return Ok(vec![entry]);
        }
    }
    let inside = [name, b"/"].concat();
    let Ok(first) = index.find_prefix(inside.clone()) else {
        return Ok(Vec::new());
    };
    Ok((first..index.len())
        .filter_map(|position| index.get(position))
        .take_while(|entry| entry.path.starts_with(&inside))
        .filter(|entry| !own.contains(&entry.path))
        .collect())
}

/// Whether [tree] has a folder called [name].
pub(super) fn is_folder_in(tree: Option<&git2::Tree<'_>>, name: &[u8]) -> bool {
    let entry = git_path(name).map(|name| tree.and_then(|tree| tree.get_path(name).ok()));
    matches!(entry, Ok(Some(entry)) if entry.kind() == Some(ObjectType::Tree))
}

/// Whether one of [names] is a folder above [name] or lies below it.
pub(super) fn shares_place(names: &BTreeSet<Vec<u8>>, name: &[u8]) -> bool {
    let inside = [name, b"/"].concat();
    names
        .range(inside.clone()..)
        .next()
        .is_some_and(|other| other.starts_with(&inside))
        || folders_above(name).any(|folder| names.contains(folder))
}

/// Whether writing [name] to the disk would remove a file that is not [own].
pub(super) fn is_occupied_on_disk(
    workdir: &Path,
    name: &[u8],
    own: &HashSet<Vec<u8>>,
) -> Result<bool, GitError> {
    for folder in folders_above(name) {
        let is_file = std::fs::symlink_metadata(workdir.join(git_path(folder)?))
            .is_ok_and(|metadata| !metadata.is_dir());
        if is_file {
            return Ok(!own.contains(folder));
        }
    }
    has_other_files(workdir, name, own)
}

fn has_other_files(
    workdir: &Path,
    folder: &[u8],
    own: &HashSet<Vec<u8>>,
) -> Result<bool, GitError> {
    let path = workdir.join(git_path(folder)?);
    if !std::fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_dir()) {
        return Ok(false);
    }
    for entry in std::fs::read_dir(path).map_err(GitError::from_io)? {
        let entry = entry.map_err(GitError::from_io)?;
        let name = child_name(folder, entry.file_name().as_encoded_bytes());
        if own.contains(&name) {
            continue;
        }
        let is_folder = entry.file_type().map_err(GitError::from_io)?.is_dir();
        if !is_folder || has_other_files(workdir, &name, own)? {
            return Ok(true);
        }
    }
    Ok(false)
}
