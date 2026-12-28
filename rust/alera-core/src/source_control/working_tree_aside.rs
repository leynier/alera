//! Files that stand where a checkout has to write. They are moved into Git's
//! own folder first and deleted only after the checkout succeeded, so a checkout
//! that fails costs nobody a file.

use super::working_tree_left::quoted;
use super::working_tree_removal::removable_path;
use super::*;

#[derive(Default)]
pub(super) struct FilesAside {
    folder: Option<PathBuf>,
    /// Where each file was and where it is now.
    files: Vec<(PathBuf, PathBuf)>,
}

impl FilesAside {
    /// Moves every file of [names] or none.
    pub(super) fn move_from<'a>(
        repo: &Repository,
        workspace_path: &str,
        names: impl IntoIterator<Item = &'a [u8]>,
    ) -> Result<Self, GitError> {
        let mut aside = Self::default();
        for name in names {
            if let Err(error) = aside.take(repo, workspace_path, name) {
                return Err(aside.put_back(error));
            }
        }
        Ok(aside)
    }

    fn take(
        &mut self,
        repo: &Repository,
        workspace_path: &str,
        name: &[u8],
    ) -> Result<(), GitError> {
        let Some(from) = removable_path(workspace_path, name)? else {
            return Ok(());
        };
        let folder = match &self.folder {
            Some(folder) => folder,
            None => {
                let folder = tempfile::Builder::new()
                    .prefix("alera-discard-")
                    .tempdir_in(repo.path())
                    .map_err(GitError::from_io)?;
                self.folder.insert(folder.keep())
            }
        };
        let to = folder.join(git_path(name)?);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(GitError::from_io)?;
        }
        std::fs::rename(&from, &to).map_err(|error| {
            let name = String::from_utf8_lossy(name);
            GitError::new(
                GitErrorKind::Conflict,
                format!("\"{name}\" stands where another file has to be restored, and it could not be moved: {error}. Nothing was discarded. Discard \"{name}\" on its own first."),
            )
        })?;
        self.files.push((from, to));
        Ok(())
    }

    /// Undoes the move after [cause] and returns the error to report. A file
    /// whose place is taken by now stays where it is, and the error says where.
    pub(super) fn put_back(self, cause: GitError) -> GitError {
        let Some(folder) = self.folder else {
            return cause;
        };
        let mut kept = Vec::new();
        for (from, to) in self.files.iter().rev() {
            if let Some(parent) = from.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let is_free = std::fs::symlink_metadata(from).is_err();
            if !is_free || std::fs::rename(to, from).is_err() {
                kept.push(to.strip_prefix(&folder).unwrap_or(to).to_string_lossy());
            }
        }
        if kept.is_empty() {
            let _ = std::fs::remove_dir_all(&folder);
            return cause;
        }
        GitError::new(
            cause.kind,
            format!(
                "{}. Not put back, but kept in \"{}\": {}.",
                cause.context.trim_end_matches('.'),
                folder.display(),
                quoted(&kept)
            ),
        )
    }

    pub(super) fn delete(self) -> Result<(), GitError> {
        self.folder.map_or(Ok(()), |folder| {
            std::fs::remove_dir_all(folder).map_err(GitError::from_io)
        })
    }
}

/// Refuses while another Git process holds the index of [repo]. A checkout would
/// only fail at its end, after it had changed files.
pub(super) fn reject_locked_index(repo: &Repository) -> Result<(), GitError> {
    if std::fs::symlink_metadata(repo.path().join("index.lock")).is_err() {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        "Another Git process is using this repository. Nothing was discarded. Try again when it has finished. If none is running, remove the file index.lock from its Git folder.",
    ))
}
