use std::borrow::Cow;
use std::path::{Component, Path, PathBuf};

use git2::Repository;

use super::working_tree_named_path::names_shown_as;
use super::{GitError, GitErrorKind};

pub struct GitPathContext {
    workspace_prefix: String,
    /// The same prefix as Git stores it, for names that are not valid UTF-8.
    exact_prefix: Vec<u8>,
    /// `None` for the whole repository, which is never asked about one path.
    workspace_root: Option<PathBuf>,
}

impl GitPathContext {
    pub fn new(repo: &Repository, workspace_path: &str) -> Result<Self, GitError> {
        let Some(workdir) = repo.workdir() else {
            return Err(GitError::new(GitErrorKind::NotARepository, workspace_path));
        };
        let repo_root = canonicalize_lossy(workdir);
        let workspace_root = canonicalize_lossy(Path::new(workspace_path));
        let prefix = workspace_root.strip_prefix(&repo_root).ok();
        Ok(Self {
            workspace_prefix: prefix.map(path_to_repo_string).unwrap_or_default(),
            exact_prefix: prefix.map(exact_path_bytes).unwrap_or_default(),
            workspace_root: Some(workspace_root),
        })
    }

    pub(super) fn repository_root() -> Self {
        Self {
            workspace_prefix: String::new(),
            exact_prefix: Vec::new(),
            workspace_root: None,
        }
    }

    /// The workspace-relative bytes of a repository path, without the slash
    /// Git puts after an untracked directory.
    pub(super) fn exact_workspace_path<'a>(&self, repo_path: &'a [u8]) -> Option<&'a [u8]> {
        let repo_path = repo_path.strip_suffix(b"/").unwrap_or(repo_path);
        if self.exact_prefix.is_empty() {
            return Some(repo_path);
        }
        repo_path
            .strip_prefix(self.exact_prefix.as_slice())?
            .strip_prefix(b"/")
    }

    pub(super) fn exact_repo_path(&self, workspace_path: &[u8]) -> Vec<u8> {
        if self.exact_prefix.is_empty() {
            workspace_path.to_vec()
        } else if workspace_path.is_empty() {
            self.exact_prefix.clone()
        } else {
            [self.exact_prefix.as_slice(), workspace_path].join(&b'/')
        }
    }

    pub fn is_workspace_root(&self) -> bool {
        self.workspace_prefix.is_empty()
    }

    pub fn to_workspace_path(&self, repo_path: &str) -> Option<String> {
        let repo_path = normalize_repo_path(repo_path);
        if self.workspace_prefix.is_empty() {
            return Some(repo_path);
        }
        if repo_path == self.workspace_prefix {
            return None;
        }
        repo_path
            .strip_prefix(&(self.workspace_prefix.clone() + "/"))
            .map(ToString::to_string)
    }

    pub fn to_repo_path(&self, workspace_path: &str) -> String {
        let workspace_path = if self.reads_as_windows_path(workspace_path) {
            normalize_repo_path(&workspace_path.replace('\\', "/"))
        } else {
            normalize_repo_path(workspace_path)
        };
        if self.workspace_prefix.is_empty() {
            workspace_path
        } else if workspace_path.is_empty() {
            self.workspace_prefix.clone()
        } else {
            format!("{}/{workspace_path}", self.workspace_prefix)
        }
    }
}

impl GitPathContext {
    /// A Windows app can ask a unix host for a diff with its own separator. The
    /// text is read that way only when no file has it as its real name.
    fn reads_as_windows_path(&self, workspace_path: &str) -> bool {
        if cfg!(windows) || !workspace_path.contains('\\') {
            return false;
        }
        let Some(root) = &self.workspace_root else {
            return false;
        };
        let shown = normalize_repo_path(workspace_path);
        Repository::discover(root)
            .ok()
            .and_then(|repo| names_shown_as(&repo, self, root, &shown).ok())
            .is_some_and(|names| names.is_empty())
    }
}

fn canonicalize_lossy(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn path_to_repo_string(path: &Path) -> String {
    path.components()
        .filter_map(|component| {
            let text = component.as_os_str().to_string_lossy();
            if text.is_empty() {
                None
            } else {
                Some(text.to_string())
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn exact_path_bytes(path: &Path) -> Vec<u8> {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.as_encoded_bytes()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(&b'/')
}

/// Only Windows separates folders with a backslash. Elsewhere it is part of a
/// name, and turning it into a slash names another file.
pub(super) fn normalize_repo_path(path: &str) -> String {
    let path = if cfg!(windows) {
        Cow::Owned(path.replace('\\', "/"))
    } else {
        Cow::Borrowed(path)
    };
    path.split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}
