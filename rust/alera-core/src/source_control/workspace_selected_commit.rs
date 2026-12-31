use super::user_git::{self, ExternalFilters, ScratchIndex};
use super::working_tree_case_names::reject_confused_names;
use super::working_tree_commit::require_identity;
use super::working_tree_named_path::{git_path, NamedPath};
use super::workspace_comparison::{require_stored_tree, ComparedWorkspace};
use super::{
    current_head_commit, git_diff_paths::GitPathContext, open_repo, repository_has_conflicts,
    GitError, GitErrorKind, GitWorkspaceComparison,
};
use git2::{Commit, Diff, Index, IndexEntry, Oid, Repository, RepositoryState};
use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

struct IndexLock(PathBuf);

impl IndexLock {
    /// Puts [content] in the place of [index] and gives the lock up.
    fn replace(&self, content: &Path, index: &Path) -> Result<(), GitError> {
        let content = fs::read(content).map_err(GitError::from_io)?;
        fs::write(&self.0, content).map_err(GitError::from_io)?;
        fs::rename(&self.0, index).map_err(GitError::from_io)
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// What a file looks like without reading it.
type FileStamp = Option<(u64, Option<SystemTime>)>;

fn file_stamp(repo: &Repository, file: &Path) -> FileStamp {
    let found = fs::symlink_metadata(repo.workdir()?.join(file)).ok()?;
    Some((found.len(), found.modified().ok()))
}

pub fn git_commit_selected(
    path: String,
    snapshot: GitWorkspaceComparison,
    file_paths: Vec<String>,
    message: String,
) -> Result<String, GitError> {
    let repo = open_repo(&path)?;
    if repo.state() != RepositoryState::Clean || repository_has_conflicts(&repo)? {
        return Err(GitError::new(
            GitErrorKind::Conflict,
            "finish the current Git operation before committing",
        ));
    }
    if message.trim().is_empty() || file_paths.is_empty() {
        return Err(GitError::new(
            GitErrorKind::NothingToCommit,
            "select files and enter a commit message",
        ));
    }
    let paths = GitPathContext::new(&repo, &path)?;
    let mut selected = BTreeSet::new();
    let mut groups = Vec::new();
    for file in &file_paths {
        if file.is_empty()
            || Path::new(file).is_absolute()
            || (cfg!(windows) && file.contains('\\'))
            || Path::new(file)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(GitError::new(
                GitErrorKind::WorkspaceScope,
                "invalid selected file path",
            ));
        }
        let entry = snapshot
            .entries
            .iter()
            .find(|entry| entry.path == *file)
            .ok_or_else(|| {
                GitError::new(
                    GitErrorKind::WorkspaceScope,
                    "selected file is outside the snapshot",
                )
            })?;
        let mut names = Vec::new();
        for name in std::iter::once(file).chain(&entry.old_path) {
            let name = NamedPath::resolve(&repo, &paths, &path, name)?.ok_or_else(|| {
                GitError::new(
                    GitErrorKind::Conflict,
                    "files changed; review the commit again",
                )
            })?;
            names.push(name.repo_path);
        }
        selected.extend(names.iter().cloned());
        groups.push(names);
    }
    reject_confused_names(&repo, &groups)?;
    let index_path = repo
        .index()
        .map_err(GitError::from_git2)?
        .path()
        .ok_or_else(|| GitError::new(GitErrorKind::Conflict, "repository index is unavailable"))?
        .to_path_buf();
    // Hold Git's standard index lock through validation, the commit and index
    // reconciliation, so another client cannot have its staged work overwritten
    // or check out another branch. Git itself commits from an index of its own.
    let lock = index_path.with_extension("lock");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(GitError::from_io)?;
    let lock = IndexLock(lock);
    let filters = ExternalFilters::new(&repo)?;
    let mut filtered = Vec::new();
    for file in &selected {
        let path = git_path(file)?;
        if filters.applies_to(path)? {
            filtered.push((file.as_slice(), file_stamp(&repo, path)));
        }
    }
    let compared = ComparedWorkspace::with_head(&path)?;
    let current = &compared.comparison;
    if current.head_oid != snapshot.head_oid
        || current.head_ref != snapshot.head_ref
        || current.tree_oid != snapshot.tree_oid
        || current.index_oid != snapshot.index_oid
    {
        return Err(changed());
    }
    if !snapshot.head_ref.starts_with("refs/heads/") {
        return Err(GitError::new(
            GitErrorKind::DetachedHead,
            "check out a branch before committing",
        ));
    }
    let names = filtered.iter().map(|(file, _)| *file).collect::<Vec<_>>();
    let mut filtered_entries = filters.store(&names)?;
    for (file, stamp) in filtered {
        // The filter read the file after it was compared.
        if file_stamp(&repo, git_path(file)?) != stamp {
            return Err(changed());
        }
    }
    let head = current_head_commit(&repo)?;
    let head_tree = head.as_ref().map(|head| head.tree()).transpose();
    let head_tree = head_tree.map_err(GitError::from_git2)?;
    let mut head_index = Index::new().map_err(GitError::from_git2)?;
    if let Some(tree) = &head_tree {
        head_index.read_tree(tree).map_err(GitError::from_git2)?;
    }

    // HEAD with the selected files. What is staged besides them stays out.
    let commit_index_file = ScratchIndex::copy_of(&repo)?;
    let mut commit_index = commit_index_file.open()?;
    let staged = repo
        .diff_tree_to_index(head_tree.as_ref(), Some(&commit_index), None)
        .map_err(GitError::from_git2)?;
    take_entries(&mut commit_index, &changed_names(&staged), |file| {
        Ok(head_index.get_path(git_path(file)?, 0))
    })?;
    // The comparison wrote nothing, so the repository gets the files here.
    let mut files = compared.files(&repo);
    take_entries(
        &mut commit_index,
        &selected,
        |file| match filtered_entries.remove(file) {
            Some(entry) => Ok(Some(entry)),
            None => files.store(git_path(file)?),
        },
    )?;
    commit_index.write().map_err(GitError::from_git2)?;
    let tree = commit_index
        .write_tree_to(&repo)
        .map_err(GitError::from_git2)?;
    let head_tree = head_tree.map(|tree| tree.id());
    if head_tree == Some(tree) {
        return Err(GitError::new(
            GitErrorKind::NothingToCommit,
            "selected files have no changes",
        ));
    }
    require_identity(&repo)?;
    require_stored_tree(&path, head_tree, tree)?;
    user_git::commit(
        Path::new(&path),
        message.trim(),
        false,
        Some(commit_index_file.path()),
    )?;
    let commit = made_commit(&repo, &snapshot.head_ref, head.map(|head| head.id()), tree)?;
    let commit_tree = commit.tree().map_err(GitError::from_git2)?;
    let update_index = || -> Result<(), GitError> {
        let committed = commit_index_file.open()?;
        let mut final_index = Index::new().map_err(GitError::from_git2)?;
        final_index
            .read_tree(&commit_tree)
            .map_err(GitError::from_git2)?;
        let next_file = ScratchIndex::copy_of(&repo)?;
        let mut next = next_file.open()?;
        // A hook can change more files. What was staged for them before stays.
        let expected_tree = repo.find_tree(tree).map_err(GitError::from_git2)?;
        let by_hooks = repo
            .diff_tree_to_tree(Some(&expected_tree), Some(&commit_tree), None)
            .map_err(GitError::from_git2)?;
        let mut names = selected.clone();
        for name in changed_names(&by_hooks) {
            let file = git_path(&name)?;
            let content =
                |index: &Index| index.get_path(file, 0).map(|entry| (entry.id, entry.mode));
            if content(&next) == content(&head_index) {
                names.insert(name);
            }
        }
        take_entries(&mut next, &names, |name| {
            let file = git_path(name)?;
            Ok(final_index.get_path(file, 0).map(|stored| {
                // Git has seen the file on the disk, which saves reading it again.
                let seen = committed.get_path(file, 0);
                seen.filter(|seen| (seen.id, seen.mode) == (stored.id, stored.mode))
                    .unwrap_or(stored)
            }))
        })?;
        next.write().map_err(GitError::from_git2)?;
        lock.replace(next_file.path(), &index_path)
    };
    update_index().map_err(|error| {
        GitError::new(
            GitErrorKind::Conflict,
            format!(
                "Commit {} was created, but the index could not be updated: {error}",
                commit.id()
            ),
        )
    })?;
    Ok(commit.id().to_string())
}

fn changed() -> GitError {
    GitError::new(
        GitErrorKind::Conflict,
        "files, staged changes or HEAD changed; review the commit again",
    )
}

/// The commit Git just made. Git takes the parent from HEAD when it starts, and
/// a program that moves the branch without the index lock can come before it.
/// The files were not compared with that commit, so the new one is taken back.
fn made_commit<'a>(
    repo: &'a Repository,
    head_ref: &str,
    expected_parent: Option<Oid>,
    tree: Oid,
) -> Result<Commit<'a>, GitError> {
    let commit = repo
        .find_reference(head_ref)
        .and_then(|branch| branch.peel_to_commit())
        .map_err(GitError::from_git2)?;
    let Some(parent) = commit.parents().next() else {
        return Ok(commit);
    };
    // A hook can also have made a commit on top of this one.
    if Some(parent.id()) != expected_parent && commit.tree_id() == tree && parent.tree_id() != tree
    {
        repo.reference_matching(
            head_ref,
            parent.id(),
            true,
            commit.id(),
            "alera: take back a commit of selected files",
        )
        .map_err(GitError::from_git2)?;
        return Err(changed());
    }
    Ok(commit)
}

fn changed_names(diff: &Diff<'_>) -> BTreeSet<Vec<u8>> {
    diff.deltas()
        .flat_map(|delta| {
            [delta.old_file(), delta.new_file()].map(|file| file.path_bytes().map(<[u8]>::to_vec))
        })
        .flatten()
        .collect()
}

/// Gives [index] the entry of each name, or takes the name out of it. Names go
/// out first, because a file can become a folder and the other way around.
fn take_entries(
    index: &mut Index,
    names: &BTreeSet<Vec<u8>>,
    mut entry_of: impl FnMut(&[u8]) -> Result<Option<IndexEntry>, GitError>,
) -> Result<(), GitError> {
    let mut entries = Vec::new();
    for name in names {
        let file = git_path(name)?;
        match entry_of(name)? {
            Some(entry) => entries.push(entry),
            None if index.get_path(file, 0).is_some() => {
                index.remove_path(file).map_err(GitError::from_git2)?;
            }
            None => {}
        }
    }
    for entry in &entries {
        index.add(entry).map_err(GitError::from_git2)?;
    }
    Ok(())
}
