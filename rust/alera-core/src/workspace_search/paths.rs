use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::shown_disk_paths::{ambiguous_name_message, exact_disk_path};

use super::{WorkspaceSearchError, WorkspaceSearchErrorKind, PROTECTED_NAMES};

pub(super) fn safe_regular_file_metadata(
    root: &Path,
    path: &Path,
    relative_path: &str,
) -> Result<fs::Metadata, WorkspaceSearchError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| WorkspaceSearchError::from_io(error, relative_path))?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(WorkspaceSearchError::new(
            WorkspaceSearchErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    let canonical = fs::canonicalize(path)
        .map_err(|error| WorkspaceSearchError::from_io(error, relative_path))?;
    if !canonical.starts_with(root) {
        return Err(WorkspaceSearchError::new(
            WorkspaceSearchErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    Ok(metadata)
}

pub(super) fn resolve_replace_file(
    root: &Path,
    relative_path: &str,
) -> Result<(PathBuf, fs::Metadata), WorkspaceSearchError> {
    if is_protected_relative_path(relative_path) {
        return Err(WorkspaceSearchError::new(
            WorkspaceSearchErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    let path = exact_disk_path(root, Path::new(relative_path))
        .map_err(|error| WorkspaceSearchError::from_io(error, relative_path))?
        .ok_or_else(|| {
            WorkspaceSearchError::new(
                WorkspaceSearchErrorKind::InvalidPath,
                ambiguous_name_message(relative_path),
            )
        })?;
    let path = root.join(path);
    let metadata = safe_regular_file_metadata(root, &path, relative_path)?;
    Ok((path, metadata))
}

pub(super) fn should_walk_entry(root: &Path, path: &Path) -> bool {
    path == root || !is_protected_workspace_path(root, path)
}

pub(super) fn workspace_root(path: &str) -> Result<PathBuf, WorkspaceSearchError> {
    let root = PathBuf::from(path);
    let canonical =
        fs::canonicalize(&root).map_err(|error| WorkspaceSearchError::from_io(error, path))?;
    if !canonical.is_dir() {
        return Err(WorkspaceSearchError::new(
            WorkspaceSearchErrorKind::InvalidPath,
            path,
        ));
    }
    Ok(canonical)
}

pub(super) fn relative_string(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root)
        .ok()
        .map(|path| match path.to_string_lossy() {
            // Elsewhere a backslash is part of a name.
            text if cfg!(windows) => text.replace('\\', "/"),
            text => text.into_owned(),
        })
}

pub(super) fn is_protected_relative_path(relative_path: &str) -> bool {
    relative_path
        .split(['/', '\\'])
        .any(|component| PROTECTED_NAMES.contains(&component))
}

fn is_protected_workspace_path(root: &Path, path: &Path) -> bool {
    let Ok(relative_path) = path.strip_prefix(root) else {
        return true;
    };
    relative_path.components().any(|component| match component {
        Component::Normal(name) => PROTECTED_NAMES.contains(&name.to_string_lossy().as_ref()),
        _ => false,
    })
}

pub(super) fn content_token(content: &str) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(content.as_bytes())))
}
