use git2::{build::CheckoutBuilder, ObjectType, Oid, Repository};

use super::super::working_tree_aside::reject_locked_index;
use super::super::working_tree_case_names::reject_confused_checkout;
use super::GitError;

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
        drop(commit);
        Ok(Self { child, target })
    }

    pub(in crate::source_control) fn run(&self) -> Result<(), GitError> {
        let commit = self
            .child
            .find_object(self.target, Some(ObjectType::Commit))
            .map_err(GitError::from_git2)?;
        let mut checkout = CheckoutBuilder::new();
        checkout.force();
        self.child
            .checkout_tree(&commit, Some(&mut checkout))
            .map_err(GitError::from_git2)?;
        self.child
            .set_head_detached(self.target)
            .map_err(GitError::from_git2)
    }
}
