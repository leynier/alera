use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::shown_disk_paths::{ambiguous_name_message, disk_paths_shown_as, exact_disk_path};

use super::{WorkspaceFileError, WorkspaceFileErrorKind};

/// The workspace-relative path of the entry a client shows as [relative_path].
///
/// Everything that opens or changes an entry MUST start here: joining the text
/// can reach another entry when a name is not valid UTF-8. A text that several
/// entries are shown as is refused.
pub fn exact_entry_path(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    let path = relative_components(relative_path)?;
    exact_disk_path(root, &path)
        .map_err(|error| WorkspaceFileError::from_io(error, relative_path))?
        .ok_or_else(|| {
            // The explorer shows the text of this kind, and only a fixed line for
            // most others.
            WorkspaceFileError::new(
                WorkspaceFileErrorKind::InvalidPath,
                ambiguous_name_message(relative_path),
            )
        })
}

/// Whether [parent] has an entry called [name], or another one that is shown the
/// same way: with two of those, neither could be opened or changed any more.
pub(super) fn is_name_taken(parent: &Path, name: &OsStr) -> bool {
    // A link without a target has the name as well.
    parent.join(name).symlink_metadata().is_ok() || is_shown_like_another(parent, name)
}

pub(super) fn is_shown_like_another(parent: &Path, name: &OsStr) -> bool {
    let shown = name.to_string_lossy();
    shown.contains(char::REPLACEMENT_CHARACTER)
        && disk_paths_shown_as(parent, &[shown.as_ref()])
            .is_ok_and(|paths| paths.iter().any(|path| path.as_os_str() != name))
}

fn relative_components(relative_path: &str) -> Result<PathBuf, WorkspaceFileError> {
    if relative_path.is_empty() {
        return Ok(PathBuf::new());
    }
    let path = Path::new(relative_path);
    if path.is_absolute() {
        return Err(WorkspaceFileError::new(
            WorkspaceFileErrorKind::InvalidPath,
            relative_path,
        ));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => {
                return Err(WorkspaceFileError::new(
                    WorkspaceFileErrorKind::InvalidPath,
                    relative_path,
                ));
            }
        }
    }
    Ok(out)
}
