//! Runs the installed Git for the parts of staging and committing that belong to
//! the user's own programs. libgit2 runs no hook, signs nothing, and knows no
//! filter besides line endings and `ident`, so it would store the full content
//! of a file that Git LFS keeps.

use std::{
    collections::{BTreeMap, HashMap},
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

use git2::{AttrCheckFlags, AttrValue, Config, Index, IndexEntry, Repository};

use super::{git_path, GitError, GitErrorKind};
use crate::git_cli::git_in_dir_with_input;

/// A hook can print a whole test run. The reason is at its end.
const SHOWN_ERROR_LINES: usize = 40;

/// Commits what is staged in the index of the repository, or in [index] when a
/// commit takes only some files.
pub(super) fn commit(
    dir: &Path,
    message: &str,
    amend: bool,
    index: Option<&Path>,
) -> Result<(), GitError> {
    let mut args = vec!["commit", "--quiet", "--file=-"];
    if amend {
        args.push("--amend");
    }
    run(dir, &args, index, message.as_bytes())
}

/// Says which files a program of the user converts before Git stores them.
pub(super) struct ExternalFilters<'a> {
    repo: &'a Repository,
    /// `None` when no filter is configured, which saves every lookup.
    config: Option<Config>,
}

impl<'a> ExternalFilters<'a> {
    pub(super) fn new(repo: &'a Repository) -> Result<Self, GitError> {
        let config = repo.config().map_err(GitError::from_git2)?;
        let any = {
            let mut entries = config
                .entries(Some(r"^filter\."))
                .map_err(GitError::from_git2)?;
            entries.next().is_some()
        };
        Ok(Self {
            repo,
            config: any.then_some(config),
        })
    }

    /// Whether [path] is a regular file that libgit2 would store unconverted.
    pub(super) fn applies_to(&self, path: &Path) -> Result<bool, GitError> {
        let (Some(config), Some(workdir)) = (&self.config, self.repo.workdir()) else {
            return Ok(false);
        };
        if !fs::symlink_metadata(workdir.join(path)).is_ok_and(|file| file.is_file()) {
            return Ok(false);
        }
        let filter = self
            .repo
            .get_attr_bytes(path, "filter", AttrCheckFlags::FILE_THEN_INDEX)
            .map_err(GitError::from_git2)?;
        let AttrValue::String(name) = AttrValue::from_bytes(filter) else {
            return Ok(false);
        };
        let has_program = |key: &str| {
            let value = config.get_string(&format!("filter.{name}.{key}"));
            value.is_ok_and(|program| !program.is_empty())
        };
        // Git refuses a file whose required filter has no program.
        let is_required = || config.get_bool(&format!("filter.{name}.required"));
        Ok(has_program("clean") || has_program("process") || is_required().unwrap_or(false))
    }

    /// Stores [files] as `git add` does and returns their index entries. The
    /// index of the repository stays as it is, so a filter that fails changes
    /// nothing.
    pub(super) fn store(&self, files: &[&[u8]]) -> Result<HashMap<Vec<u8>, IndexEntry>, GitError> {
        let mut entries = HashMap::new();
        if files.is_empty() {
            return Ok(entries);
        }
        let workdir = self
            .repo
            .workdir()
            .ok_or_else(|| GitError::new(GitErrorKind::NotARepository, "bare repository"))?;
        let copy = ScratchIndex::copy_of(self.repo)?;
        let args = ["update-index", "--add", "--replace", "-z", "--stdin"];
        run(workdir, &args, Some(copy.path()), &files.join(&0))?;
        let index = copy.open()?;
        for file in files {
            let entry = index.get_path(git_path(file)?, 0).ok_or_else(|| {
                let name = String::from_utf8_lossy(file);
                GitError::new(GitErrorKind::Conflict, format!("Git did not store {name}"))
            })?;
            entries.insert(file.to_vec(), entry);
        }
        Ok(entries)
    }
}

/// An index of its own in the Git folder, removed with its lock at the end.
pub(super) struct ScratchIndex(PathBuf);

impl ScratchIndex {
    pub(super) fn copy_of(repo: &Repository) -> Result<Self, GitError> {
        let index = repo.index().map_err(GitError::from_git2)?;
        let name = format!("alera-index-{}", uuid::Uuid::new_v4());
        let scratch = Self(repo.path().join(name));
        if let Some(original) = index.path().filter(|path| path.exists()) {
            fs::copy(original, &scratch.0).map_err(GitError::from_io)?;
        }
        Ok(scratch)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }

    /// Reads the file, also after Git changed it.
    pub(super) fn open(&self) -> Result<Index, GitError> {
        Index::open(&self.0).map_err(GitError::from_git2)
    }
}

impl Drop for ScratchIndex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(self.0.with_extension("lock"));
    }
}

fn run(dir: &Path, args: &[&str], index: Option<&Path>, input: &[u8]) -> Result<(), GitError> {
    let mut environment = login_shell_environment()
        .into_iter()
        .map(|(name, value)| (OsString::from(name), OsString::from(value)))
        .collect::<Vec<_>>();
    if let Some(index) = index {
        environment.push(("GIT_INDEX_FILE".into(), index.into()));
    }
    git_in_dir_with_input(dir, args, environment, input)
        .map_err(|error| GitError::new(GitErrorKind::GitCli, last_lines(&error.message)))
}

fn last_lines(message: &str) -> String {
    let lines = message.lines().collect::<Vec<_>>();
    if lines.len() <= SHOWN_ERROR_LINES {
        return message.to_string();
    }
    let end = lines[lines.len() - SHOWN_ERROR_LINES..].join("\n");
    format!("{}\n...\n{end}", lines[0])
}

/// The user's exports: an app started from the desktop has a PATH without
/// Homebrew and version managers, where `git-lfs` and the tools of a hook are.
#[cfg(all(feature = "async-process", not(test)))]
fn login_shell_environment() -> BTreeMap<String, String> {
    use crate::login_shell_environment::login_shell_command_environment;

    // A thread of its own, because a caller may already run inside a runtime.
    std::thread::spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .ok()?;
        runtime.block_on(login_shell_command_environment())
    })
    .join()
    .ok()
    .flatten()
    .unwrap_or_default()
}

#[cfg(any(not(feature = "async-process"), test))]
fn login_shell_environment() -> BTreeMap<String, String> {
    BTreeMap::new()
}

#[cfg(all(test, unix))]
#[path = "user_git_tests.rs"]
mod tests;
