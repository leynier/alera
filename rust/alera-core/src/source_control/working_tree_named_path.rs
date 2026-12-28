//! Which file a request means when its text may not be the exact name.
//!
//! A Git name that is not valid UTF-8 is shown with U+FFFD in place of the bad
//! bytes, and outside Windows a backslash in a name is shown as `/`. That text
//! can also be the real name of another file, or stand for several names. It is
//! matched against every name Git or the disk knows, and an action only runs
//! when exactly one of them reads that way.

use std::collections::BTreeSet;

use super::git_diff_impl::git_exact_changes::ExactChange;
use super::git_diff_paths::normalize_repo_path;
use super::working_tree_removal::check_file_name;
use super::*;

pub(super) enum ActionTarget {
    Everything,
    Named(NamedPath),
    /// The text stands for bytes, and no name reads that way any more.
    Gone(String),
}

pub(super) struct NamedPath {
    /// Relative to the workspace.
    pub(super) path: Vec<u8>,
    /// Relative to the repository.
    pub(super) repo_path: Vec<u8>,
    /// Whether the text is not the exact name.
    pub(super) shown_differently: bool,
}

impl ActionTarget {
    pub(super) fn resolve(
        repo: &Repository,
        paths: &GitPathContext,
        workspace_path: &str,
        text: Option<&str>,
    ) -> Result<Self, GitError> {
        let Some(text) = text else {
            return Ok(Self::Everything);
        };
        Ok(
            match NamedPath::resolve(repo, paths, workspace_path, text)? {
                Some(name) => Self::Named(name),
                None => Self::Gone(text.to_string()),
            },
        )
    }

    pub(super) fn repo_path(&self) -> Option<&[u8]> {
        match self {
            Self::Named(name) => Some(&name.repo_path),
            _ => None,
        }
    }

    pub(super) fn contains(&self, change: &ExactChange) -> bool {
        match self {
            Self::Everything => true,
            Self::Named(name) => [Some(&change.path), change.old_path.as_ref()]
                .into_iter()
                .flatten()
                .any(|path| path_is_in_scope(path, &name.path)),
            Self::Gone(_) => false,
        }
    }
}

impl NamedPath {
    /// `None` when [text] stands for bytes and no name reads that way.
    pub(super) fn resolve(
        repo: &Repository,
        paths: &GitPathContext,
        workspace_path: &str,
        text: &str,
    ) -> Result<Option<Self>, GitError> {
        relative_path(text)?;
        let shown = normalize_repo_path(text);
        if shown.is_empty() {
            // A text without a name never stands for the whole workspace: a
            // request asks for that by sending no path at all.
            return Err(not_one_name(text));
        }
        check_file_name(shown.as_bytes())?;
        let has_bytes = text.contains(char::REPLACEMENT_CHARACTER);
        let mut names = BTreeSet::new();
        if has_bytes || !cfg!(windows) {
            names = names_shown_as(repo, paths, workspace_path, &shown)?;
        }
        let path = match (names.pop_first(), names.is_empty()) {
            (Some(path), true) => path,
            (Some(_), false) => return Err(not_one_name(text)),
            (None, _) if has_bytes => return Ok(None),
            (None, _) => shown.as_bytes().to_vec(),
        };
        check_file_name(&path)?;
        Ok(Some(Self {
            repo_path: paths.exact_repo_path(&path),
            shown_differently: has_bytes || path != shown.as_bytes(),
            path,
        }))
    }
}

fn not_one_name(text: &str) -> GitError {
    GitError::new(
        GitErrorKind::Conflict,
        format!(
            "\"{text}\" does not stand for exactly one file, because of a character in a file name that Alera cannot show as it is. Nothing was changed for it. Use Git in a terminal for this file."
        ),
    )
}

/// Every name shown as [text], relative to the workspace.
fn names_shown_as(
    repo: &Repository,
    paths: &GitPathContext,
    workspace_path: &str,
    text: &str,
) -> Result<BTreeSet<Vec<u8>>, GitError> {
    let wanted = text.split('/').collect::<Vec<_>>();
    let mut names = BTreeSet::new();

    let index = repo.index().map_err(GitError::from_git2)?;
    for entry in index.iter() {
        if let Some(path) = paths.exact_workspace_path(&entry.path) {
            names.extend(leading_names(&wanted, path).into_iter().map(<[u8]>::to_vec));
        }
    }

    if let Some(mut tree) = repo.head().ok().and_then(|head| head.peel_to_tree().ok()) {
        let workspace = paths.exact_repo_path(b"");
        let mut inside = true;
        if !workspace.is_empty() {
            let subtree = tree
                .get_path(git_path(&workspace)?)
                .and_then(|entry| entry.to_object(repo))
                .and_then(|object| object.peel_to_tree());
            match subtree {
                Ok(subtree) => tree = subtree,
                Err(_) => inside = false,
            }
        }
        if inside {
            collect_tree_names(repo, &tree, &wanted, b"", &mut names)?;
        }
    }

    collect_disk_names(Path::new(workspace_path), &wanted, b"", &mut names)?;
    Ok(names)
}

/// The parts of [path] that are shown as [wanted]: the name or folder itself,
/// and what follows it as long as that adds nothing to the text.
fn leading_names<'a>(wanted: &[&str], path: &'a [u8]) -> Vec<&'a [u8]> {
    let mut wanted = wanted;
    let mut names = Vec::new();
    let mut end = 0;
    for part in path.split(|byte| *byte == b'/') {
        let Some(rest) = after_name(wanted, &String::from_utf8_lossy(part)) else {
            break;
        };
        wanted = rest;
        end += part.len();
        if wanted.is_empty() {
            names.push(&path[..end]);
        }
        end += 1;
    }
    names
}

/// What is left of [wanted] below a directory entry called [name], or `None` when
/// the entry is not shown there. One name can be shown as several folders, or
/// add nothing to the text. With nothing left to find only the latter counts.
fn after_name<'a, 'b>(wanted: &'a [&'b str], name: &str) -> Option<&'a [&'b str]> {
    let is_inside = !wanted.is_empty();
    let mut wanted = wanted;
    for part in normalize_repo_path(name)
        .split('/')
        .filter(|part| !part.is_empty())
    {
        // The entry itself is shown inside the wanted folder.
        let Some((first, rest)) = wanted.split_first() else {
            return is_inside.then_some(wanted);
        };
        if *first != part {
            return None;
        }
        wanted = rest;
    }
    Some(wanted)
}

fn collect_tree_names(
    repo: &Repository,
    tree: &git2::Tree<'_>,
    wanted: &[&str],
    parent: &[u8],
    names: &mut BTreeSet<Vec<u8>>,
) -> Result<(), GitError> {
    for entry in tree.iter() {
        let Some(rest) = after_name(wanted, &String::from_utf8_lossy(entry.name_bytes())) else {
            continue;
        };
        let path = child_name(parent, entry.name_bytes());
        if entry.kind() == Some(ObjectType::Tree) {
            let subtree = repo.find_tree(entry.id()).map_err(GitError::from_git2)?;
            collect_tree_names(repo, &subtree, rest, &path, names)?;
        }
        if rest.is_empty() {
            names.insert(path);
        }
    }
    Ok(())
}

fn collect_disk_names(
    directory: &Path,
    wanted: &[&str],
    parent: &[u8],
    names: &mut BTreeSet<Vec<u8>>,
) -> Result<(), GitError> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(GitError::from_io(error)),
    };
    for entry in entries {
        let entry = entry.map_err(GitError::from_io)?;
        let name = entry.file_name();
        let Some(rest) = after_name(wanted, &name.to_string_lossy()) else {
            continue;
        };
        let path = child_name(parent, name.as_encoded_bytes());
        if entry.file_type().map_err(GitError::from_io)?.is_dir() {
            collect_disk_names(&entry.path(), rest, &path, names)?;
        }
        if rest.is_empty() {
            names.insert(path);
        }
    }
    Ok(())
}

pub(super) fn child_name(parent: &[u8], name: &[u8]) -> Vec<u8> {
    if parent.is_empty() {
        return name.to_vec();
    }
    [parent, name].join(&b'/')
}

/// [bytes] as a path of this platform. Windows cannot spell a name that is not
/// valid UTF-8, so there it is refused instead of approximated.
pub(super) fn git_path(bytes: &[u8]) -> Result<&Path, GitError> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Ok(Path::new(std::ffi::OsStr::from_bytes(bytes)))
    }
    #[cfg(not(unix))]
    {
        std::str::from_utf8(bytes)
            .map(Path::new)
            .map_err(|_| left_unchanged(&[String::from_utf8_lossy(bytes).into_owned()]))
    }
}

/// The error for files an action cannot reach by their exact name.
pub(super) fn left_unchanged(names: &[String]) -> GitError {
    let names = names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    GitError::new(
        GitErrorKind::Conflict,
        format!(
            "Not changed, because the action could also reach another file: {names}. Use Git in a terminal for this."
        ),
    )
}
