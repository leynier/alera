//! The patch text of one compared file.
//!
//! libgit2 makes the text from two trees that contain only that file, so the
//! headers and the similarity are the ones of the whole comparison.

use git2::{DiffFindOptions, ObjectType, Oid, Patch};

use super::{
    checkout::{CheckoutStore, COMMIT_MODE},
    kept_comparisons::KeptComparison,
    memory_objects::ComparisonObjects,
    tree_ids::tree_of,
    FileChange, FileSide, GitError, GitErrorKind,
};

pub(super) const PATCH_BYTES: usize = 512 * 1024;

/// The start of the patch, and whether more follows.
pub(super) fn patch_text(
    path: &str,
    kept: &KeptComparison,
    change: &FileChange,
) -> Result<(Vec<u8>, bool), GitError> {
    let objects = ComparisonObjects::open(path)?;
    if let Some(new) = change.new.as_ref().filter(|new| new.mode != COMMIT_MODE) {
        if let Some(content) = kept.contents.get(&new.id) {
            objects.add(ObjectType::Blob, content)?;
        } else if !objects.has(new.id)? {
            if change.counts.is_none() {
                // A binary file has no lines to show, whatever its size.
                return Ok((Vec::new(), false));
            }
            let stored = CheckoutStore::new(objects.repo(), &kept.replaced_attributes)
                .and_then(|mut checkout| checkout.store(&new.path));
            if stored.ok() != Some(new.id) {
                return Err(files_changed());
            }
        }
    }
    let old_tree = single_file_tree(&objects, change.old.as_ref())?;
    let new_tree = single_file_tree(&objects, change.new.as_ref())?;
    let repo = objects.repo();
    let patch = repo.find_tree(old_tree).and_then(|old| {
        let new = repo.find_tree(new_tree)?;
        let mut diff = repo.diff_tree_to_tree(Some(&old), Some(&new), None)?;
        diff.find_similar(Some(DiffFindOptions::new().renames(true)))?;
        if diff.deltas().len() == 0 {
            return Ok(Vec::new());
        }
        match Patch::from_diff(&diff, 0)? {
            Some(mut patch) => Ok(patch.to_buf()?.to_vec()),
            None => Ok(Vec::new()),
        }
    });
    let mut patch = patch.map_err(GitError::from_git2)?;
    let truncated = patch.len() > PATCH_BYTES;
    patch.truncate(PATCH_BYTES);
    Ok((patch, truncated))
}

fn single_file_tree(objects: &ComparisonObjects, side: Option<&FileSide>) -> Result<Oid, GitError> {
    let file = side.map(|side| (side.path.clone(), side.mode, side.id));
    tree_of(file.into_iter(), |tree| objects.add(ObjectType::Tree, tree))
}

pub(super) fn files_changed() -> GitError {
    GitError::new(
        GitErrorKind::Conflict,
        "files changed since they were compared; refresh the comparison",
    )
}
