//! Workspace to repository path translation shared by the write operations.

use super::*;

use super::git_diff_paths::exact_path_bytes;

pub(super) fn repo_path_is_in_scope(path: &[u8], scope: &[u8]) -> bool {
    scope == b"." || path_is_in_scope(path, scope)
}

/// An empty scope holds nothing. The whole workspace is never spelled that way.
pub(super) fn path_is_in_scope(path: &[u8], scope: &[u8]) -> bool {
    !scope.is_empty()
        && path
            .strip_prefix(scope)
            .is_some_and(|remainder| remainder.is_empty() || remainder.starts_with(b"/"))
}

/// The repository path of the whole workspace, `.` for the root.
pub(super) fn workspace_repo_relative_path(
    repo: &Repository,
    workspace_path: &str,
) -> Result<Vec<u8>, GitError> {
    let workdir = repo
        .workdir()
        .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, workspace_path))?;
    let workdir = std::fs::canonicalize(workdir).map_err(GitError::from_io)?;
    let workspace = std::fs::canonicalize(workspace_path).map_err(GitError::from_io)?;
    let relative = workspace.strip_prefix(&workdir).map_err(|_| {
        GitError::new(
            GitErrorKind::Internal,
            "The path is outside the repository.",
        )
    })?;
    let pathspec = exact_path_bytes(relative);
    Ok(if pathspec.is_empty() {
        b".".to_vec()
    } else {
        pathspec
    })
}

pub(super) fn relative_path(path: impl AsRef<Path>) -> Result<PathBuf, GitError> {
    let source = path.as_ref();
    if source.is_absolute() {
        return Err(GitError::new(
            GitErrorKind::Internal,
            source.to_string_lossy(),
        ));
    }
    let mut out = PathBuf::new();
    for component in source.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(GitError::new(
                    GitErrorKind::Internal,
                    source.to_string_lossy(),
                ));
            }
        }
    }
    Ok(out)
}
