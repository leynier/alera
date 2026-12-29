//! A repository handle that cannot write objects to disk.
//!
//! libgit2 can only take a file into an index by writing its content as an
//! object. A comparison is a read, so its handles have one store in memory for
//! that, and know the repository's own store only as an alternate, which libgit2
//! reads and never writes.

use git2::{Blob, ObjectType, Odb, OdbLookupFlags, Oid, Repository};

use super::{open_repo, GitError, GitErrorKind};

/// Above the priorities libgit2 gives the stores on disk.
pub(super) const MEMORY_PRIORITY: i32 = 1000;

pub(super) struct ComparisonObjects {
    /// Never handed to code that creates commits: it can answer for an object
    /// that is not on disk.
    repo: Repository,
}

/// The objects of [repo] without a store that takes new ones.
pub(super) fn read_only_objects<'a>(repo: &Repository) -> Result<Odb<'a>, GitError> {
    let folder = repo.commondir().join("objects");
    let folder = folder
        .to_str()
        .ok_or_else(|| GitError::new(GitErrorKind::Internal, "the repository path is not UTF-8"))?;
    let objects = Odb::new().map_err(GitError::from_git2)?;
    objects
        .add_disk_alternate(folder)
        .map_err(GitError::from_git2)?;
    Ok(objects)
}

impl ComparisonObjects {
    pub(super) fn open(path: &str) -> Result<Self, GitError> {
        let repo = open_repo(path)?;
        let objects = read_only_objects(&repo)?;
        objects
            .add_new_mempack_backend(MEMORY_PRIORITY)
            .and_then(|_| repo.set_odb(&objects))
            .map_err(GitError::from_git2)?;
        Ok(Self { repo })
    }

    pub(super) fn repo(&self) -> &Repository {
        &self.repo
    }

    pub(super) fn has(&self, id: Oid) -> Result<bool, GitError> {
        has_object(&self.repo, id)
    }

    /// Adds an object unless the repository or this handle already has it.
    pub(super) fn add(&self, kind: ObjectType, content: &[u8]) -> Result<Oid, GitError> {
        let id = Oid::hash_object(kind, content).map_err(GitError::from_git2)?;
        if !self.has(id)? {
            self.repo
                .odb()
                .and_then(|odb| odb.write(kind, content))
                .map_err(GitError::from_git2)?;
        }
        Ok(id)
    }

    /// A file, or an empty one. A diff follows the attributes of the repository
    /// its first file belongs to.
    pub(super) fn blob_or_empty(&self, id: Option<Oid>) -> Result<Blob<'_>, GitError> {
        let id = id.map_or_else(|| self.add(ObjectType::Blob, b""), Ok)?;
        self.repo.find_blob(id).map_err(GitError::from_git2)
    }
}

pub(super) fn has_object(repo: &Repository, id: Oid) -> Result<bool, GitError> {
    let odb = repo.odb().map_err(GitError::from_git2)?;
    Ok(odb.exists_ext(id, OdbLookupFlags::NO_REFRESH))
}
