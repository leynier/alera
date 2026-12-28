use std::collections::HashSet;
use std::path::Path;

use git2::{build::CheckoutBuilder, Object, ObjectType, Oid, Repository};

use super::super::working_tree_aside::reject_locked_index;
use super::super::working_tree_case_names::reject_confused_checkout;
use super::super::working_tree_named_path::git_path;
use super::super::working_tree_occupied::is_occupied_on_disk;
use super::{GitError, GitErrorKind};

/// A submodule that can go back to a commit: everything that can refuse it is
/// checked before the first change of an action.
pub(in crate::source_control) struct SubmoduleMove {
    child: Repository,
    target: Oid,
}

impl SubmoduleMove {
    pub(super) fn prepare(child: Repository, target: Oid) -> Result<Self, GitError> {
        reject_locked_index(&child)?;
        let commit = child
            .find_object(target, Some(ObjectType::Commit))
            .map_err(GitError::from_git2)?;
        reject_confused_checkout(&child, &commit)?;
        reject_occupied_places(&child, &commit)?;
        drop(commit);
        Ok(Self { child, target })
    }

    pub(in crate::source_control) fn run(&self) -> Result<(), GitError> {
        let commit = self
            .child
            .find_object(self.target, Some(ObjectType::Commit))
            .map_err(GitError::from_git2)?;
        // The submodule has no changes of its own, so nothing has to be forced.
        let mut checkout = CheckoutBuilder::new();
        checkout.safe().overwrite_ignored(false);
        self.child
            .checkout_tree(&commit, Some(&mut checkout))
            .map_err(GitError::from_git2)?;
        self.child
            .set_head_detached(self.target)
            .map_err(GitError::from_git2)
    }
}

/// Refuses when a file that comes back would replace one that Git does not
/// track, which status leaves out when Git ignores it.
fn reject_occupied_places(child: &Repository, target: &Object<'_>) -> Result<(), GitError> {
    let current = child.head().and_then(|head| head.peel_to_tree()).ok();
    let target = target.peel_to_tree().map_err(GitError::from_git2)?;
    let diff = child
        .diff_tree_to_tree(current.as_ref(), Some(&target), None)
        .map_err(GitError::from_git2)?;
    let index = child.index().map_err(GitError::from_git2)?;
    let tracked = index.iter().map(|entry| entry.path).collect::<HashSet<_>>();
    let workdir = child.workdir().unwrap_or_else(|| Path::new(""));
    for delta in diff.deltas() {
        let Some(name) = delta.new_file().path_bytes() else {
            continue;
        };
        if tracked.contains(name) {
            continue;
        }
        let holds_a_file = std::fs::symlink_metadata(workdir.join(git_path(name)?))
            .is_ok_and(|metadata| !metadata.is_dir());
        if holds_a_file || is_occupied_on_disk(workdir, name, &tracked)? {
            let name = String::from_utf8_lossy(name);
            return Err(GitError::new(
                GitErrorKind::Conflict,
                format!("A submodule has a file that Git does not track in the place of \"{name}\". Nothing was discarded. Move that file first."),
            ));
        }
    }
    Ok(())
}
