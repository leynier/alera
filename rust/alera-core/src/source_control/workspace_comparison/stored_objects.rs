//! Writes the files of a commit to the repository after a comparison that wrote
//! nothing, and proves that the commit does not depend on an object that was
//! only in memory.

use git2::{Delta, IndexEntry, Oid, Repository};

use super::{
    checkout::{store_file, COMMIT_MODE},
    kept_comparisons::KeptComparison,
    memory_objects::has_object,
    open_repo, GitError, GitErrorKind,
};

/// Stores the content that was compared for [entry] in [repo], which has to be
/// the repository itself and never the object layer of a comparison. A file
/// that was not held is read again and has to be the same.
pub(super) fn store_compared_file(
    repo: &Repository,
    compared: &KeptComparison,
    entry: &IndexEntry,
) -> Result<(), GitError> {
    if entry.mode == COMMIT_MODE {
        return Ok(());
    }
    let stored = match compared.contents.get(&entry.id) {
        Some(content) => repo.blob(content).map_err(GitError::from_git2)?,
        None if has_object(repo, entry.id)? => return Ok(()),
        None => store_file(repo, &entry.path, &compared.replaced_attributes)?,
    };
    if stored == entry.id {
        return Ok(());
    }
    Err(GitError::new(
        GitErrorKind::Conflict,
        "files, staged changes or HEAD changed; review the commit again",
    ))
}

/// Fails unless a repository opened just now has [commit] and every object that
/// it adds to its parent.
pub(in crate::source_control) fn require_stored_commit(
    path: &str,
    commit: Oid,
) -> Result<(), GitError> {
    #[cfg(test)]
    super::read_hook::run(std::path::Path::new(".git"));
    let repo = open_repo(path)?;
    let commit = repo.find_commit(commit).map_err(GitError::from_git2)?;
    let tree = commit.tree().map_err(GitError::from_git2)?;
    let parent = commit.parent(0).and_then(|parent| parent.tree()).ok();
    // Reads every folder that changed, and asks for every file that did.
    let diff = repo
        .diff_tree_to_tree(parent.as_ref(), Some(&tree), None)
        .map_err(GitError::from_git2)?;
    let odb = repo.odb().map_err(GitError::from_git2)?;
    for delta in diff.deltas() {
        let new = delta.new_file();
        if delta.status() != Delta::Deleted && u32::from(new.mode()) != COMMIT_MODE {
            odb.read_header(new.id()).map_err(GitError::from_git2)?;
        }
    }
    Ok(())
}
