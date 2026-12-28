use std::path::{Component, Path, PathBuf};

use git2::Repository;

use super::{GitError, GitErrorKind};

pub struct GitPathContext {
    workspace_prefix: String,
    /// The same prefix as Git stores it, for names that are not valid UTF-8.
    exact_prefix: Vec<u8>,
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
        })
    }

    pub(super) fn repository_root() -> Self {
        Self {
            workspace_prefix: String::new(),
            exact_prefix: Vec::new(),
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
        let workspace_path = normalize_repo_path(workspace_path);
        if self.workspace_prefix.is_empty() {
            workspace_path
        } else if workspace_path.is_empty() {
            self.workspace_prefix.clone()
        } else {
            format!("{}/{workspace_path}", self.workspace_prefix)
        }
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

pub(super) fn normalize_repo_path(path: &str) -> String {
    path.replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}
