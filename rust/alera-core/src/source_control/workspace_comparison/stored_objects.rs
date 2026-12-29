//! Writes the files of a commit to the repository after a comparison that wrote
//! nothing, and proves that the commit does not depend on an object that was
//! only in memory.

use std::path::Path;

use git2::{Delta, Index, IndexEntry, Oid, Repository};

use super::{
    checkout::{CheckoutStore, COMMIT_MODE},
    index_entry,
    kept_comparisons::KeptComparison,
    memory_objects::has_object,
    open_repo, GitError, GitErrorKind,
};

/// Stores compared files in a repository, which has to be the repository itself
/// and never the object layer of a comparison.
pub(in crate::source_control) struct ComparedFiles<'a> {
    pub(super) repo: &'a Repository,
    pub(super) index: &'a Index,
    pub(super) kept: &'a KeptComparison,
    /// Made for the first file that was not held.
    pub(super) checkout: Option<CheckoutStore<'a>>,
}

impl ComparedFiles<'_> {
    /// Writes the compared version of [file] and returns what a tree says about
    /// it, or `None` when the checkout does not have it. A file that was not held
    /// is read again and has to be the same.
    pub(in crate::source_control) fn store(
        &mut self,
        file: &Path,
    ) -> Result<Option<IndexEntry>, GitError> {
        let Some(entry) = self.index.get_path(file, 0) else {
            return Ok(None);
        };
        let content = self.kept.contents.get(&entry.id);
        let is_stored =
            entry.mode == COMMIT_MODE || (content.is_none() && has_object(self.repo, entry.id)?);
        if !is_stored {
            let id = match content {
                Some(content) => self.repo.blob(content).map_err(GitError::from_git2)?,
                None => {
                    let attributes = &self.kept.replaced_attributes;
                    let checkout = match &mut self.checkout {
                        Some(checkout) => checkout,
                        none => none.insert(CheckoutStore::new(self.repo, attributes)?),
                    };
                    checkout.store(&entry.path)?
                }
            };
            if id != entry.id {
                return Err(GitError::new(
                    GitErrorKind::Conflict,
                    "files, staged changes or HEAD changed; review the commit again",
                ));
            }
        }
        Ok(Some(index_entry(&entry.path, entry.mode, entry.id)))
    }
}

/// Fails unless a repository opened just now has [commit] and every object that
/// it adds to its parent.
pub(in crate::source_control) fn require_stored_commit(
    path: &str,
    commit: Oid,
) -> Result<(), GitError> {
    #[cfg(test)]
    super::read_hook::run(Path::new(".git"));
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
