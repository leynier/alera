//! The last check before source control removes a file. It does not trust the
//! callers: whatever the path says, the workspace itself, Git's own folder and
//! everything outside the workspace stay.

use super::*;

/// Refuses a repository or workspace path that names no file, leaves its root,
/// or passes through Git's own folder.
pub(super) fn check_file_name(name: &[u8]) -> Result<(), GitError> {
    let is_file_name = !name.is_empty()
        && name.split(|byte| *byte == b'/').all(|part| {
            !part.is_empty()
                && part != b"."
                && part != b".."
                && !is_git_folder(part)
                // Windows would read it as a separator and reach another file.
                && !(cfg!(windows) && part.contains(&b'\\'))
        });
    if is_file_name {
        return Ok(());
    }
    Err(refused(&String::from_utf8_lossy(name)))
}

fn is_git_folder(part: &[u8]) -> bool {
    // Windows drops dots and spaces at the end of a name.
    let end = part
        .iter()
        .rposition(|byte| !cfg!(windows) || !matches!(byte, b'.' | b' '))
        .map_or(0, |last| last + 1);
    part[..end].eq_ignore_ascii_case(b".git")
        || (cfg!(windows) && part.eq_ignore_ascii_case(b"git~1"))
}

fn refused(name: &str) -> GitError {
    GitError::new(
        GitErrorKind::WorkspaceScope,
        format!("\"{name}\" is not a file of this workspace. Nothing was removed."),
    )
}

/// Removes one file or link. [name] is relative to the workspace.
pub(super) fn remove_workspace_file(workspace_path: &str, name: &[u8]) -> Result<(), GitError> {
    match removable_path(workspace_path, name)? {
        Some(path) => std::fs::remove_file(path).map_err(GitError::from_io),
        None => Ok(()),
    }
}

/// The place of a file or link that may be removed, or `None` when it is gone.
/// Git lists files one by one, so a folder is never one of them.
pub(super) fn removable_path(
    workspace_path: &str,
    name: &[u8],
) -> Result<Option<PathBuf>, GitError> {
    check_file_name(name)?;
    let shown = String::from_utf8_lossy(name);
    let root = std::fs::canonicalize(workspace_path).map_err(GitError::from_io)?;
    let path = root.join(relative_path(git_path(name)?)?);
    let parent = path.parent().ok_or_else(|| refused(&shown))?;
    let is_link = |folder: &Path| {
        std::fs::symlink_metadata(folder).is_ok_and(|metadata| metadata.file_type().is_symlink())
    };
    let mut folders = parent
        .ancestors()
        .take_while(|folder| *folder != root && folder.starts_with(&root));
    if folders.any(is_link) {
        return Err(refused(&shown));
    }
    let parent = match std::fs::canonicalize(parent) {
        Ok(parent) => parent,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(GitError::from_io(error)),
    };
    if path == root || root.starts_with(&path) || !parent.starts_with(&root) {
        return Err(refused(&shown));
    }
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(GitError::from_io(error)),
    };
    if metadata.is_dir() {
        return Err(refused(&shown));
    }
    Ok(Some(path))
}
