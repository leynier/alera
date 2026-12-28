//! The checkout as Git would store it, with only a bounded part of its content.

use std::{
    collections::{BTreeMap, HashSet},
    fs::{symlink_metadata, File},
    io::Read,
    path::Path,
};

use git2::{
    AttrCheckFlags, AttrValue, DiffFlags, DiffOptions, Index, ObjectType, Oid, Patch, Repository,
    Tree,
};

use super::{
    git_path, index_entry,
    memory_objects::{read_only_objects, ComparisonObjects, MEMORY_PRIORITY},
    open_repo,
    tree_ids::tree_of,
    GitError, GitErrorKind,
};

/// Another repository, which is only known by its commit.
pub(super) const COMMIT_MODE: u32 = 0o160000;
const FILE_KIND: u32 = 0o170000;
const REGULAR_FILE: u32 = 0o100000;

/// How libgit2 tells text from binary in a diff: a zero byte near the start, or
/// a size above the first limit unless an attribute says text. It compares no
/// lines above the second one.
const TEXT_CHECK_BYTES: usize = 8000;
const TEXT_LIMIT: u64 = 512 * 1024 * 1024;
const LINE_LIMIT: u64 = 1023 * 1024 * 1024;

#[derive(Clone, Copy)]
pub(super) struct ComparisonLimits {
    /// The content of a file above this size is not held.
    pub(super) file: u64,
    /// How much content one comparison holds.
    pub(super) total: u64,
}

pub(super) const COMPARISON_LIMITS: ComparisonLimits = ComparisonLimits {
    file: 4 * 1024 * 1024,
    total: 8 * 1024 * 1024,
};

/// Added and removed lines, or `None` for a binary file.
pub(super) type LineCounts = Option<(u32, u32)>;

/// A file whose content was read and dropped. No object store has it.
pub(super) struct DroppedFile {
    pub(super) id: Oid,
    pub(super) mode: u32,
    pub(super) counts: LineCounts,
    /// Whether the base has no such file.
    pub(super) is_new: bool,
}

pub(super) struct Checkout {
    pub(super) index: Index,
    pub(super) index_id: Oid,
    pub(super) tree_id: Oid,
    /// The tree without the dropped new files, which exists in the object layer.
    pub(super) held_tree: Oid,
    /// Objects that only the object layer has.
    pub(super) held: HashSet<Oid>,
    pub(super) dropped: BTreeMap<Vec<u8>, DroppedFile>,
    /// Tracked attribute files that changed or are gone, in the order of the walk.
    pub(super) replaced_attributes: Vec<Vec<u8>>,
}

struct Change {
    path: Vec<u8>,
    exists: bool,
    mode: u32,
}

/// Takes the files into an index the way `git add -A` does.
pub(super) fn read_checkout(
    path: &str,
    objects: &ComparisonObjects,
    base: &Tree<'_>,
    limits: ComparisonLimits,
) -> Result<Checkout, GitError> {
    let mut original = objects.repo().index().map_err(GitError::from_git2)?;
    let index_id = original.write_tree().map_err(GitError::from_git2)?;
    let mut index = copy_index(&original)?;
    let workdir = objects.repo().workdir().unwrap_or(Path::new(""));

    // Every file goes through this store, which is emptied after each one.
    let scratch = open_repo(path)?;
    let store = read_only_objects(&scratch)?;
    let memory = store
        .add_new_mempack_backend(MEMORY_PRIORITY)
        .map_err(GitError::from_git2)?;
    scratch
        .set_odb(&store)
        .and_then(|()| scratch.set_index(&mut index))
        .map_err(GitError::from_git2)?;

    let mut held = HashSet::new();
    let mut held_bytes = 0;
    let mut dropped = BTreeMap::new();
    let mut replaced_attributes = Vec::new();
    for untracked in [false, true] {
        for change in changes(&scratch, &index, untracked)? {
            let file = git_path(&change.path)?;
            dropped.remove(&change.path);
            if !untracked
                && file
                    .file_name()
                    .is_some_and(|name| name == ".gitattributes")
            {
                replaced_attributes.push(change.path.clone());
            }
            if !change.exists {
                index.remove_path(file).map_err(GitError::from_git2)?;
                continue;
            }
            #[cfg(test)]
            super::read_hook::run(file);
            let full_path = workdir.join(file);
            if untracked
                && change.mode & FILE_KIND == REGULAR_FILE
                && symlink_metadata(&full_path)
                    .is_ok_and(|found| found.is_file() && found.len() > limits.file)
                && base_version(base, file, change.mode).is_none()
                && !may_have_filter(&scratch, file)?
            {
                let new = hash_new_file(objects, &full_path, file, change.mode)?;
                if !objects.has(new.id)? {
                    dropped.insert(change.path, new);
                    continue;
                }
            }
            index.add_path(file).map_err(GitError::from_git2)?;
            let Some(entry) = index
                .get_path(file, 0)
                .filter(|entry| entry.mode != COMMIT_MODE)
            else {
                continue;
            };
            if objects.has(entry.id)? {
                continue;
            }
            let content = scratch.find_blob(entry.id).map_err(GitError::from_git2)?;
            memory.reset().map_err(GitError::from_git2)?;
            let size = content.size() as u64;
            if size <= limits.file && held_bytes + size <= limits.total {
                held.insert(objects.add(ObjectType::Blob, content.content())?);
                held_bytes += size;
                continue;
            }
            let old = base_version(base, file, entry.mode);
            let is_new = old.is_none();
            let old = objects.blob_or_empty(old)?;
            let patch = Patch::from_blobs(&old, Some(file), &content, Some(file), None);
            let new = DroppedFile {
                id: entry.id,
                mode: entry.mode,
                counts: patch_counts(&patch.map_err(GitError::from_git2)?)?,
                is_new,
            };
            dropped.insert(change.path, new);
        }
    }

    // libgit2 takes an entry without an object only in an index of its own.
    let mut nothing = Index::new().map_err(GitError::from_git2)?;
    scratch
        .set_index(&mut nothing)
        .map_err(GitError::from_git2)?;
    for (path, file) in &dropped {
        index
            .add(&index_entry(path, file.mode, file.id))
            .map_err(GitError::from_git2)?;
    }
    let files = || index.iter().map(|entry| (entry.path, entry.mode, entry.id));
    let held_files = files().filter(|(path, ..)| !dropped.get(path).is_some_and(|new| new.is_new));
    let held_tree = tree_of(held_files, |tree| objects.add(ObjectType::Tree, tree))?;
    let tree_id = if dropped.is_empty() {
        held_tree
    } else {
        tree_of(files(), |tree| {
            Oid::hash_object(ObjectType::Tree, tree).map_err(GitError::from_git2)
        })?
    };
    Ok(Checkout {
        index,
        index_id,
        tree_id,
        held_tree,
        held,
        dropped,
        replaced_attributes,
    })
}

fn copy_index(original: &Index) -> Result<Index, GitError> {
    #[cfg(test)]
    super::read_hook::run(Path::new(".git/index"));
    let mut index = Index::new().map_err(GitError::from_git2)?;
    for entry in original.iter() {
        index.add(&entry).map_err(GitError::from_git2)?;
    }
    Ok(index)
}

/// What `git add -u` (without [untracked]) or `git add -A` would act on.
fn changes(repo: &Repository, index: &Index, untracked: bool) -> Result<Vec<Change>, GitError> {
    let mut options = DiffOptions::new();
    options
        .include_typechange(true)
        .include_untracked(untracked)
        .recurse_untracked_dirs(untracked);
    let diff = repo
        .diff_index_to_workdir(Some(index), Some(&mut options))
        .map_err(GitError::from_git2)?;
    let changes = diff.deltas().filter_map(|delta| {
        let exists = delta.new_file().exists();
        let file = if exists {
            delta.new_file()
        } else {
            delta.old_file()
        };
        Some(Change {
            path: file.path_bytes()?.to_vec(),
            exists,
            mode: u32::from(file.mode()),
        })
    });
    Ok(changes.collect())
}

/// The file the base has at [path]. A link in place of a file is a new file.
fn base_version(base: &Tree<'_>, path: &Path, mode: u32) -> Option<Oid> {
    base.get_path(path)
        .ok()
        .filter(|entry| entry.filemode() as u32 & FILE_KIND == mode & FILE_KIND)
        .map(|entry| entry.id())
}

/// Whether libgit2 has to say how the file is stored. Which filter it would
/// apply, and whether that changes anything, is its own matter.
fn may_have_filter(repo: &Repository, path: &Path) -> Result<bool, GitError> {
    let config = repo.config().map_err(GitError::from_git2)?;
    if config
        .get_string("core.autocrlf")
        .is_ok_and(|value| value != "false")
    {
        return Ok(true);
    }
    for name in ["text", "crlf", "eol", "ident"] {
        let value = repo
            .get_attr_bytes(path, name, AttrCheckFlags::FILE_THEN_INDEX)
            .map_err(GitError::from_git2)?;
        if AttrValue::from_bytes(value) != AttrValue::Unspecified {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Hashes a file and counts its lines without holding it.
fn hash_new_file(
    objects: &ComparisonObjects,
    full_path: &Path,
    path: &Path,
    mode: u32,
) -> Result<DroppedFile, GitError> {
    let id = Oid::hash_file(ObjectType::Blob, full_path).map_err(GitError::from_git2)?;
    let mut content = File::open(full_path).map_err(GitError::from_io)?;
    let size = content.metadata().map_err(GitError::from_io)?.len();
    let mut start = vec![0; TEXT_CHECK_BYTES.min(size as usize)];
    content.read_exact(&mut start).map_err(GitError::from_io)?;
    // A zero byte makes libgit2 say whether an attribute decides.
    let sample = if size > TEXT_LIMIT { b"\0" } else { &start[..] };
    let nothing = objects.blob_or_empty(None)?;
    let patch = Patch::from_blob_and_buffer(&nothing, Some(path), sample, Some(path), None);
    let is_text = patch_counts(&patch.map_err(GitError::from_git2)?)?.is_some();
    let counts = if is_text && size <= LINE_LIMIT {
        Some((count_lines(&start, content, size)?, 0))
    } else {
        None
    };
    Ok(DroppedFile {
        id,
        mode,
        counts,
        is_new: true,
    })
}

/// Counts the lines of [start] and of what follows it in [content].
pub(super) fn count_lines(start: &[u8], mut content: File, size: u64) -> Result<u32, GitError> {
    let mut buffer = vec![0; 256 * 1024];
    let (mut lines, mut total, mut last) = (0, 0, b'\n');
    let mut chunk = start;
    while let Some(end) = chunk.last() {
        last = *end;
        total += chunk.len() as u64;
        lines += chunk.iter().filter(|byte| **byte == b'\n').count();
        let read = content.read(&mut buffer).map_err(GitError::from_io)?;
        chunk = &buffer[..read];
    }
    if total != size {
        return Err(GitError::new(
            GitErrorKind::Internal,
            "failed to read file into stream",
        ));
    }
    Ok(lines as u32 + u32::from(last != b'\n'))
}

/// The lines a patch adds and removes.
pub(super) fn patch_counts(patch: &Patch<'_>) -> Result<LineCounts, GitError> {
    if patch.delta().flags().contains(DiffFlags::BINARY) {
        return Ok(None);
    }
    let (_, added, removed) = patch.line_stats().map_err(GitError::from_git2)?;
    Ok(Some((added as u32, removed as u32)))
}

/// Writes files of the checkout to a repository as `git add` would, and leaves
/// its index as it is. One copy of the index serves all files.
///
/// libgit2 follows the attributes of the checkout and also those of the index.
/// The comparison had put the replaced ones into its index when it came to a
/// later tracked file, and all of them when it came to the new files.
pub(super) struct CheckoutStore<'a> {
    repo: &'a Repository,
    replaced_attributes: &'a [Vec<u8>],
    original: Index,
    index: Index,
}

impl<'a> CheckoutStore<'a> {
    pub(super) fn new(
        repo: &'a Repository,
        replaced_attributes: &'a [Vec<u8>],
    ) -> Result<Self, GitError> {
        let original = repo.index().map_err(GitError::from_git2)?;
        Ok(Self {
            repo,
            replaced_attributes,
            index: copy_index(&original)?,
            original,
        })
    }

    /// Returns the id of the stored file. The order of the calls does not matter.
    pub(super) fn store(&mut self, path: &[u8]) -> Result<Oid, GitError> {
        let file = git_path(path)?;
        #[cfg(test)]
        super::read_hook::run(file);
        let is_new = self.original.get_path(file, 0).is_none();
        for name in self.replaced_attributes {
            let attributes = git_path(name)?;
            let changed = if is_new || name.as_slice() < path {
                // What the checkout has instead is read from there.
                self.index.remove_path(attributes)
            } else {
                let entry = self.original.get_path(attributes, 0);
                entry.map_or(Ok(()), |entry| self.index.add(&entry))
            };
            changed.map_err(GitError::from_git2)?;
        }
        let repo = self.repo;
        repo.set_index(&mut self.index)
            .map_err(GitError::from_git2)?;
        let stored = self.index.add_path(file);
        repo.set_index(&mut self.original)
            .map_err(GitError::from_git2)?;
        stored.map_err(GitError::from_git2)?;
        let entry = self.index.get_path(file, 0);
        Ok(entry.map_or(Oid::ZERO_SHA1, |entry| entry.id))
    }
}
