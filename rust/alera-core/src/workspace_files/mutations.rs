//! Workspace file mutations shared by the desktop bridge and the runtime host,
//! so a save, rename or delete follows the same containment and protection
//! rules whether the checkout is local or on a satellite host.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use crate::shown_disk_paths::passes_a_link;

use super::exact_entry_path::{exact_entry_path, is_name_taken, is_shown_like_another};
use super::listing::{entry_for_path, WorkspaceExplorerEntry};
use super::{
    content_token, is_protected_workspace_path, modified_millis, relative_string, workspace_root,
    WorkspaceFileError, WorkspaceFileErrorKind,
};

const COPY_SUFFIX: &str = " copy";

/// What a write leaves on disk, enough for a client to refresh its buffer
/// identity without a second read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenWorkspaceFile {
    pub relative_path: String,
    pub content_token: String,
    pub modified_millis: i64,
    pub size: u64,
}

/// Overwrites an existing regular file. With `expected_content_token` and
/// `overwrite_if_changed == false`, a file whose token no longer matches is
/// left untouched and reported as [`WorkspaceFileErrorKind::Conflict`].
pub fn write_workspace_file(
    workspace_path: &str,
    relative_path: &str,
    content: &[u8],
    expected_content_token: Option<&str>,
    overwrite_if_changed: bool,
) -> Result<WrittenWorkspaceFile, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    reject_protected(relative_path)?;
    let path = resolve_existing(&root, relative_path)?;
    let canonical_relative_path = relative_string(&root, &path)?;
    reject_protected(&canonical_relative_path)?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !metadata.is_file() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    if !overwrite_if_changed {
        if let Some(expected) = expected_content_token {
            if expected != content_token(&metadata) {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::Conflict,
                    relative_path,
                ));
            }
        }
    }
    fs::write(&path, content).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    let metadata =
        fs::metadata(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    Ok(WrittenWorkspaceFile {
        relative_path: canonical_relative_path,
        content_token: content_token(&metadata),
        modified_millis: modified_millis(&metadata),
        size: metadata.len(),
    })
}

pub fn create_workspace_file(
    workspace_path: &str,
    parent_relative_path: &str,
    name: &str,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    let parent = resolve_folder(&root, parent_relative_path)?;
    let relative_path = join_relative(parent_relative_path, &sanitize_name(name)?);
    reject_protected(&relative_path)?;
    let path = resolve_new_child(&root, &parent, name)?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    created_entry(&root, &path, relative_path)
}

pub fn create_workspace_directory(
    workspace_path: &str,
    parent_relative_path: &str,
    name: &str,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    let parent = resolve_folder(&root, parent_relative_path)?;
    let relative_path = join_relative(parent_relative_path, &sanitize_name(name)?);
    reject_protected(&relative_path)?;
    let path = resolve_new_child(&root, &parent, name)?;
    fs::create_dir(&path).map_err(|error| WorkspaceFileError::from_io(error, &relative_path))?;
    created_entry(&root, &path, relative_path)
}

pub fn rename_workspace_entry(
    workspace_path: &str,
    relative_path: &str,
    new_name: &str,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    reject_protected(relative_path)?;
    let path = resolve_entry(&root, relative_path)?;
    let parent = path.parent().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path)
    })?;
    let new_name = sanitize_name(new_name)?;
    reject_protected(&new_name)?;
    let destination = parent.join(&new_name);
    if is_name_taken(parent, new_name.as_ref()) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::AlreadyExists,
            new_name,
        ));
    }
    ensure_inside_existing_parent(&root, &destination)?;
    fs::rename(&path, &destination)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    created_entry(&root, &destination, relative_path.to_string())
}

pub fn copy_workspace_entry(
    workspace_path: &str,
    relative_path: &str,
    target_parent_relative_path: &str,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    reject_protected(relative_path)?;
    let source = resolve_entry(&root, relative_path)?;
    reject_symlink(&source, relative_path)?;
    let target_parent = resolve_folder(&root, target_parent_relative_path)?;
    let name = source.file_name().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path)
    })?;
    let destination = unique_copy_destination(&target_parent, name);
    ensure_not_descendant(&source, &destination)?;
    copy_recursively(&source, &destination)?;
    created_entry(&root, &destination, relative_path.to_string())
}

pub fn move_workspace_entry(
    workspace_path: &str,
    relative_path: &str,
    target_parent_relative_path: &str,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    reject_protected(relative_path)?;
    let source = resolve_entry(&root, relative_path)?;
    reject_symlink(&source, relative_path)?;
    let target_parent = resolve_folder(&root, target_parent_relative_path)?;
    let name = source.file_name().ok_or_else(|| {
        WorkspaceFileError::new(WorkspaceFileErrorKind::InvalidPath, relative_path)
    })?;
    let destination = target_parent.join(name);
    if is_name_taken(&target_parent, name) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::AlreadyExists,
            destination.to_string_lossy(),
        ));
    }
    ensure_not_descendant(&source, &destination)?;
    fs::rename(&source, &destination)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    created_entry(&root, &destination, relative_path.to_string())
}

/// Deletes a file or directory. With `use_trash` it goes to the platform trash
/// or stays where it is: whoever asked for the trash never loses the item for
/// good because the trash did not work.
pub fn delete_workspace_entry(
    workspace_path: &str,
    relative_path: &str,
    use_trash: bool,
) -> Result<(), WorkspaceFileError> {
    delete_entry_with(workspace_path, relative_path, use_trash, |path| {
        trash::delete(path).map_err(|error| error.to_string())
    })
}

pub(super) fn delete_entry_with(
    workspace_path: &str,
    relative_path: &str,
    use_trash: bool,
    move_to_trash: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), WorkspaceFileError> {
    let root = workspace_root(workspace_path)?;
    reject_protected(relative_path)?;
    let path = resolve_entry(&root, relative_path)?;
    if use_trash {
        return move_to_trash(&path).map_err(|error| {
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::Io,
                format!(
                    "{relative_path} could not be moved to the trash and was not deleted: {error}"
                ),
            )
        });
    }
    let metadata = fs::symlink_metadata(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if metadata.is_dir() && !metadata.file_type().is_symlink() {
        fs::remove_dir_all(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))
    } else {
        fs::remove_file(&path).map_err(|error| WorkspaceFileError::from_io(error, relative_path))
    }
}

fn created_entry(
    root: &Path,
    path: &Path,
    relative_path: String,
) -> Result<WorkspaceExplorerEntry, WorkspaceFileError> {
    entry_for_path(root, path)?
        .ok_or_else(|| WorkspaceFileError::new(WorkspaceFileErrorKind::NotFound, relative_path))
}

fn resolve_existing(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    let path = root.join(exact_entry_path(root, relative_path)?);
    let canonical = fs::canonicalize(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !canonical.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    Ok(canonical)
}

/// The folder a new entry goes into.
fn resolve_folder(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    let folder = resolve_existing(root, relative_path)?;
    // A link can lead to a protected folder that the text does not name.
    reject_protected(&relative_string(root, &folder)?)?;
    Ok(folder)
}

/// The place of an entry an action changes or takes away. It is always inside
/// the workspace and never the workspace itself, a protected folder or the
/// target of a link.
fn resolve_entry(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    let relative = exact_entry_path(root, relative_path)?;
    if relative.as_os_str().is_empty() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    if is_protected_workspace_path(&relative) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::ProtectedPath,
            relative_path,
        ));
    }
    if passes_a_link(root, &relative) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            format!(
                "\"{relative_path}\" is reached through a link. Use the folder the link points to."
            ),
        ));
    }
    let path = root.join(relative);
    let parent = path.parent().unwrap_or(root);
    let parent = fs::canonicalize(parent)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if !parent.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            relative_path,
        ));
    }
    fs::symlink_metadata(&path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    Ok(path)
}

fn reject_symlink(path: &Path, relative_path: &str) -> Result<(), WorkspaceFileError> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            relative_path,
        ));
    }
    Ok(())
}

fn resolve_new_child(
    root: &Path,
    parent: &Path,
    name: &str,
) -> Result<PathBuf, WorkspaceFileError> {
    let name = sanitize_name(name)?;
    let destination = parent.join(&name);
    ensure_inside_existing_parent(root, &destination)?;
    if is_shown_like_another(parent, name.as_ref()) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::AlreadyExists,
            name,
        ));
    }
    Ok(destination)
}

fn ensure_inside_existing_parent(
    root: &Path,
    destination: &Path,
) -> Result<(), WorkspaceFileError> {
    let parent = destination.parent().ok_or_else(|| {
        WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            destination.to_string_lossy(),
        )
    })?;
    let canonical_parent = fs::canonicalize(parent)
        .map_err(|error| WorkspaceFileError::from_io(error, parent.to_string_lossy()))?;
    if !canonical_parent.starts_with(root) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::OutsideWorkspace,
            destination.to_string_lossy(),
        ));
    }
    Ok(())
}

fn sanitize_name(name: &str) -> Result<String, WorkspaceFileError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            name,
        ));
    }
    Ok(trimmed.to_string())
}

fn reject_protected(relative_path: &str) -> Result<(), WorkspaceFileError> {
    if is_protected_workspace_path(Path::new(relative_path)) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::ProtectedPath,
            relative_path,
        ));
    }
    Ok(())
}

fn join_relative(parent: &str, name: &str) -> String {
    let parent = parent.trim_matches('/');
    if parent.is_empty() {
        name.to_string()
    } else {
        format!("{parent}/{name}")
    }
}

fn unique_copy_destination(parent: &Path, name: &OsStr) -> PathBuf {
    let initial = parent.join(name);
    if !is_name_taken(parent, name) {
        return initial;
    }
    let stem = initial.file_stem().unwrap_or(OsStr::new("item"));
    let mut index = 1;
    loop {
        let mut candidate = stem.to_os_string();
        candidate.push(COPY_SUFFIX);
        if index > 1 {
            candidate.push(format!(" {index}"));
        }
        if let Some(extension) = initial.extension() {
            candidate.push(".");
            candidate.push(extension);
        }
        if !is_name_taken(parent, &candidate) {
            return parent.join(candidate);
        }
        index += 1;
    }
}

fn ensure_not_descendant(source: &Path, destination: &Path) -> Result<(), WorkspaceFileError> {
    let canonical_source = fs::canonicalize(source)
        .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    let canonical_parent = destination
        .parent()
        .and_then(|parent| fs::canonicalize(parent).ok())
        .unwrap_or_else(|| destination.to_path_buf());
    if canonical_parent.starts_with(&canonical_source) {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            destination.to_string_lossy(),
        ));
    }
    Ok(())
}

fn copy_recursively(source: &Path, destination: &Path) -> Result<(), WorkspaceFileError> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    if metadata.file_type().is_symlink() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            source.to_string_lossy(),
        ));
    }
    if metadata.is_dir() {
        fs::create_dir(destination)
            .map_err(|error| WorkspaceFileError::from_io(error, destination.to_string_lossy()))?;
        for result in fs::read_dir(source)
            .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?
        {
            let entry = result
                .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
            copy_recursively(&entry.path(), &destination.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        fs::copy(source, destination)
            .map_err(|error| WorkspaceFileError::from_io(error, source.to_string_lossy()))?;
    } else {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::Unsupported,
            source.to_string_lossy(),
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "mutations_tests.rs"]
mod tests;
