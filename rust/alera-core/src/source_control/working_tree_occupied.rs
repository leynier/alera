//! What stands where an action would put a file. An action never makes room by
//! changing a file that it does not name.

use std::collections::HashSet;

use super::*;

/// Every folder above [name].
fn folders_above(name: &[u8]) -> impl Iterator<Item = &[u8]> {
    name.iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'/')
        .map(|(end, _)| &name[..end])
}

/// Whether adding [name] to the index would drop an entry that is not [own].
pub(super) fn is_occupied_in_index(
    index: &Index,
    name: &[u8],
    own: &HashSet<Vec<u8>>,
) -> Result<bool, GitError> {
    for folder in folders_above(name) {
        if !own.contains(folder) && index.get_path(git_path(folder)?, 0).is_some() {
            return Ok(true);
        }
    }
    let inside = [name, b"/"].concat();
    let Ok(first) = index.find_prefix(inside.clone()) else {
        return Ok(false);
    };
    let entries = (first..index.len()).filter_map(|position| index.get(position));
    Ok(entries
        .take_while(|entry| entry.path.starts_with(&inside))
        .any(|entry| !own.contains(&entry.path)))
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
