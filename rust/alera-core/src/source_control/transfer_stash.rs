//! The stash that takes local changes to another checkout. It holds everything
//! Git moves, and the source keeps everything else: ignored files, other
//! repositories, and whatever another program writes during the move.

use git2::{IndexEntry, StashFlags, Tree};

use super::unsaved_places::{
    check_stash, is_unseen, left_out_files, not_saved, workdir, ASSUME_UNCHANGED, SKIP_WORKTREE,
};
use super::working_tree_aside::reject_locked_index;
use super::working_tree_discard::restrict_checkout;
use super::working_tree_left::quoted;
use super::working_tree_occupied::folders_above;
use super::working_tree_stash::drop_stash;
use super::*;

#[path = "other_programs.rs"]
pub(crate) mod other_programs;
#[path = "swapped_files.rs"]
mod swapped_files;
#[cfg(all(test, target_os = "linux"))]
#[path = "transfer_stash_tests.rs"]
mod tests;

#[cfg(all(test, target_os = "linux"))]
use other_programs::OTHER_PROGRAM;
use other_programs::{reached, During};
use swapped_files::SwappedFiles;

type Names = BTreeSet<Vec<u8>>;
pub(super) type Entries = BTreeMap<Vec<u8>, IndexEntry>;

/// Saves all changes and untracked files and leaves the work tree as it is.
/// `None` when there is nothing to save.
pub(crate) fn save_transfer_stash(
    repo: &mut Repository,
    message: &str,
) -> Result<Option<Oid>, GitError> {
    reject_locked_index(repo)?;
    path_text(repo)?;
    check_stash(repo, true)?;
    let signature = Signature::now("Alera", "alera@example.com").map_err(GitError::from_git2)?;
    // Without this flag libgit2 also removes a new folder as a whole, with the
    // ignored files and repositories in it.
    let flags = StashFlags::INCLUDE_UNTRACKED | StashFlags::KEEP_ALL;
    // libgit2 takes a file that a sparse checkout leaves out for a deleted one.
    // Only the index in memory says otherwise while the stash is saved.
    let mut index = repo.index().map_err(GitError::from_git2)?;
    for mut entry in left_out_files(repo)? {
        entry.flags |= ASSUME_UNCHANGED;
        index.add(&entry).map_err(GitError::from_git2)?;
    }
    let saved = repo.stash_save(&signature, message, Some(flags));
    index.read(true).map_err(GitError::from_git2)?;
    match saved {
        Ok(oid) => Ok(Some(oid)),
        Err(error) => match not_saved(repo, error) {
            Some(error) => Err(error),
            None => Ok(None),
        },
    }
}

/// Whether this process saved the stash, or goes on after one that stopped.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Take {
    New,
    Resumed,
}

/// Takes exactly what [stash] holds out of the work tree, or nothing. When
/// nothing was taken a new stash goes away again, together with the [reference]
/// that names it. In any other case the error names it.
pub(crate) fn take_stashed_changes(
    repo: &Repository,
    stash: Oid,
    reference: Option<&str>,
    take: Take,
) -> Result<(), GitError> {
    let Err((error, is_all_back)) = StashedChanges::read(repo, stash, take)
        .map_err(|error| (error, true))
        .and_then(|changes| changes.take())
    else {
        return Ok(());
    };
    // libgit2 has no text for some errors of the disk.
    let context = match error.context.as_str() {
        "" | "no error" => "Git could not write a file and gave no reason, the disk may be full",
        context => context.trim_end_matches('.'),
    };
    if take == Take::New && is_all_back && drop_stash(repo, stash, reference).is_ok() {
        return Err(GitError::new(
            error.kind,
            format!("Nothing was moved: {context}."),
        ));
    }
    Err(GitError::new(
        error.kind,
        format!("{context}; recovery stash {stash} retained"),
    ))
}

struct StashedChanges<'a> {
    repo: &'a Repository,
    workdir: &'a Path,
    root: &'a str,
    folder: PathBuf,
    is_resumed: bool,
    base: Tree<'a>,
    committed: Entries,
    /// The files as the stash holds them, untracked ones included.
    saved: Entries,
    /// The places where the two differ.
    names: Names,
    staged: Oid,
}

impl<'a> StashedChanges<'a> {
    fn read(repo: &'a Repository, stash: Oid, take: Take) -> Result<Self, GitError> {
        let workdir = workdir(repo)?;
        let folder = repo.path().join(format!("alera-move-{stash}"));
        let commit = repo.find_commit(stash).map_err(GitError::from_git2)?;
        let base = commit.parent(0).and_then(|commit| commit.tree());
        let base = base.map_err(GitError::from_git2)?;
        let committed = entries_of(&base)?;
        let mut saved = entries_of(&commit.tree().map_err(GitError::from_git2)?)?;
        // A new file that was staged and then deleted can count as still there.
        saved.retain(|name, _| committed.contains_key(name) || !holds_nothing(workdir, name));
        if commit.parent_count() > 2 {
            let untracked = commit.parent(2).and_then(|commit| commit.tree());
            saved.extend(entries_of(&untracked.map_err(GitError::from_git2)?)?);
        }
        // They are nowhere to be taken from, and stay left out.
        let mut left_out = HashSet::new();
        for entry in left_out_files(repo)? {
            saved.remove(&entry.path);
            left_out.insert(entry.path);
        }
        let is_same = |name: &Vec<u8>| match (committed.get(name), saved.get(name)) {
            (Some(one), Some(other)) => (one.id, one.mode) == (other.id, other.mode),
            (one, other) => one.is_none() && other.is_none(),
        };
        let names = committed
            .keys()
            .chain(saved.keys())
            .filter(|name| !is_same(name) && !left_out.contains(*name))
            .cloned()
            .collect();
        let staged = commit.parent(1).map_err(GitError::from_git2)?.tree_id();
        Ok(Self {
            repo,
            workdir,
            root: path_text(repo)?,
            folder,
            is_resumed: take == Take::Resumed,
            base,
            committed,
            saved,
            names,
            staged,
        })
    }

    /// An error also tells whether everything is in its place again.
    fn take(self) -> Result<(), (GitError, bool)> {
        reached(During::Saved);
        self.prepare().map_err(|error| {
            // What is left of a process that stopped is not removed here.
            let is_new = !self.is_resumed;
            if is_new {
                let _ = std::fs::remove_dir_all(&self.folder);
            }
            (error, true)
        })?;
        reached(During::Compared);
        let mut files = SwappedFiles::new(self.workdir, self.folder.clone());
        if let Err(error) = self.swap(&mut files) {
            return Err(self.put_back(&files, error));
        }
        // The content is in the stash, so what stays behind here is only a copy.
        let _ = std::fs::remove_dir_all(&self.folder);
        Ok(())
    }

    /// Everything that can refuse the move before the first file goes.
    fn prepare(&self) -> Result<(), GitError> {
        reject_locked_index(self.repo)?;
        if self.is_resumed {
            swapped_files::remove_unfinished_copies(self.workdir, &self.names)?;
        }
        self.check_index()?;
        if self.folder.exists() {
            let mut changed = self.changed_in(&self.folder.join("taken"), &self.saved)?;
            // It may also have stopped while it put the files back.
            let undone = self.folder.join("undone");
            let is_not_saved = self.changed_in(&undone, &self.saved)?;
            let is_not_committed = self.changed_in(&undone, &self.committed)?;
            let is_new =
                |name: &Vec<u8>| is_not_saved.contains(name) || !self.saved.contains_key(name);
            changed.extend(is_not_committed.into_iter().filter(is_new));
            if !changed.is_empty() {
                return Err(changed_meanwhile(&changed, Some(&self.folder)));
            }
            std::fs::remove_dir_all(&self.folder).map_err(GitError::from_io)?;
        }
        let changed = self.changed_in_place()?;
        if !changed.is_empty() {
            return Err(changed_meanwhile(&changed, None));
        }
        self.write_committed(&self.folder.join("base"))
    }

    fn swap(&self, files: &mut SwappedFiles<'_>) -> Result<(), GitError> {
        // A process that stopped has already dealt with some of them.
        let done = match self.is_resumed {
            true => self.already_taken()?,
            false => Names::new(),
        };
        for name in &self.names {
            if !self.is_file(&self.saved, name) || done.contains(name) {
                continue;
            }
            files.take(self.root, name)?;
            if self.is_file(&self.committed, name) {
                files.put_committed(name)?;
            }
        }
        files.remove_empty_folders()?;
        for name in &self.names {
            if !holds_nothing(self.workdir, name) {
                continue;
            }
            if self.is_file(&self.committed, name) {
                files.put_committed(name)?;
            } else if self.committed.contains_key(name) {
                // A submodule without its files is an empty folder.
                files.put_folder(name)?;
            }
        }
        reached(During::Swapped);
        let changed = self.changed_in(&files.taken_folder(), &self.saved)?;
        if !changed.is_empty() {
            return Err(changed_meanwhile(&changed, None));
        }
        self.check_index()?;
        self.reset_index()?;
        reached(During::Indexed);
        Ok(())
    }

    fn put_back(&self, files: &SwappedFiles<'_>, error: GitError) -> (GitError, bool) {
        let again = self.folder.join("again");
        // Without a whole copy the content of each file decides.
        if self.write_committed(&again).is_err() {
            let _ = std::fs::remove_dir_all(&again);
        }
        let is_committed = |name: &[u8], file: &Path| {
            let is_file = file.symlink_metadata().is_ok_and(|it| it.is_file());
            let content = Oid::hash_file(ObjectType::Blob, file);
            let committed = self.committed.get(name);
            is_file && matches!((content, committed), (Ok(id), Some(entry)) if id == entry.id)
        };
        let kept = files.put_back(&again, &is_committed);
        if kept.is_empty() {
            let _ = std::fs::remove_dir_all(&self.folder);
            return (error, true);
        }
        let mut context = error.context.trim_end_matches('.').to_string();
        let folder = self.folder.display();
        if !kept.taken.is_empty() {
            context = format!(
                "{context}. Another program wrote to the place of these files, so they were not put back, but kept in \"{folder}\": {}",
                quoted(&Vec::from_iter(&kept.taken))
            );
        }
        if let Some(reason) = &kept.reason {
            context = format!(
                "{context}. These files could not be put back ({reason}) and were kept in \"{folder}\": {}",
                quoted(&Vec::from_iter(&kept.failed))
            );
        }
        (GitError::new(error.kind, context), false)
    }

    fn is_file(&self, entries: &Entries, name: &[u8]) -> bool {
        entries.get(name).is_some_and(|entry| !is_submodule(entry))
    }

    /// The places that hold nothing any more, or the committed file again.
    fn already_taken(&self) -> Result<Names, GitError> {
        let committed = self
            .names
            .iter()
            .filter_map(|name| self.committed.get(name));
        let differs = differences(self.repo, committed)?;
        let is_done = |name: &&Vec<u8>| {
            holds_nothing(self.workdir, name)
                || (self.is_file(&self.committed, name) && !differs.contains(*name))
        };
        Ok(self.names.iter().filter(is_done).cloned().collect())
    }

    /// The files of the checkout that are not what the stash holds.
    fn changed_in_place(&self) -> Result<Names, GitError> {
        // What Git knows about an unchanged file saves reading it.
        let index = self.repo.index().map_err(GitError::from_git2)?;
        let mut known = index
            .iter()
            .map(|entry| (entry.path.clone(), entry))
            .collect::<Entries>();
        known.retain(|name, entry| {
            !self.names.contains(name)
                && self
                    .saved
                    .get(name)
                    .is_some_and(|saved| (saved.id, saved.mode) == (entry.id, entry.mode))
        });
        let expected = self
            .saved
            .iter()
            .map(|(name, entry)| known.get(name).unwrap_or(entry));
        let mut changed = differences(self.repo, expected)?;
        let new_files = self
            .names
            .iter()
            .filter(|name| !self.saved.contains_key(*name) && holds_a_file(self.workdir, name));
        changed.extend(new_files.cloned());
        if self.is_resumed {
            let done = self.already_taken()?;
            changed.retain(|name| !done.contains(name));
        }
        Ok(changed)
    }

    /// The files in [folder] that are not those of [entries].
    fn changed_in(&self, folder: &Path, entries: &Entries) -> Result<Names, GitError> {
        if !folder.exists() {
            return Ok(Names::new());
        }
        let mut changed = differences(&view_of(self.root, folder, entries)?, entries.values())?;
        changed.retain(|name| !holds_nothing(folder, name));
        Ok(changed)
    }

    /// Writes the committed version of all [names] below [folder].
    fn write_committed(&self, folder: &Path) -> Result<(), GitError> {
        std::fs::create_dir_all(folder).map_err(GitError::from_io)?;
        let names = self
            .names
            .iter()
            .filter(|name| self.is_file(&self.committed, name))
            .cloned()
            .collect::<Vec<_>>();
        if names.is_empty() {
            return Ok(());
        }
        let mut checkout = CheckoutBuilder::new();
        checkout.force().update_index(false);
        restrict_checkout(&mut checkout, names)?;
        let view = view_of(self.root, folder, &self.committed)?;
        let base = view.find_tree(self.base.id());
        let base = base.map_err(GitError::from_git2)?;
        view.checkout_tree(base.as_object(), Some(&mut checkout))
            .map_err(GitError::from_git2)
    }

    fn check_index(&self) -> Result<(), GitError> {
        let mut index = self.repo.index().map_err(GitError::from_git2)?;
        index.read(false).map_err(GitError::from_git2)?;
        let staged = index
            .write_tree_to(self.repo)
            .map_err(GitError::from_git2)?;
        if staged == self.staged || (self.is_resumed && staged == self.base.id()) {
            return Ok(());
        }
        Err(GitError::new(
            GitErrorKind::Conflict,
            "another program staged files during the move. Try again",
        ))
    }

    /// Gives the index its committed content and keeps what a person told Git
    /// about its files.
    fn reset_index(&self) -> Result<(), GitError> {
        let mut index = self.repo.index().map_err(GitError::from_git2)?;
        let flags = index
            .iter()
            .filter(is_unseen)
            .map(|entry| (entry.path.clone(), entry))
            .collect::<Entries>();
        index.read_tree(&self.base).map_err(GitError::from_git2)?;
        for (name, flagged) in &flags {
            if let Some(mut entry) = index.get_path(git_path(name)?, 0) {
                entry.flags |= flagged.flags & ASSUME_UNCHANGED;
                entry.flags_extended |= flagged.flags_extended & SKIP_WORKTREE;
                index.add(&entry).map_err(GitError::from_git2)?;
            }
        }
        index.write().map_err(GitError::from_git2)
    }
}

fn is_submodule(entry: &IndexEntry) -> bool {
    entry.mode & 0o170000 == 0o160000
}

pub(super) fn entries_of(tree: &Tree<'_>) -> Result<Entries, GitError> {
    let mut index = Index::new().map_err(GitError::from_git2)?;
    index.read_tree(tree).map_err(GitError::from_git2)?;
    Ok(index
        .iter()
        .map(|entry| (entry.path.clone(), entry))
        .collect())
}

/// The names of [entries] whose content, kind or mode is another one in the work
/// tree of [repo]. Nothing is written for it.
pub(super) fn differences<'a>(
    repo: &Repository,
    entries: impl IntoIterator<Item = &'a IndexEntry>,
) -> Result<Names, GitError> {
    let files = entries.into_iter().filter(|entry| !is_submodule(entry));
    let mut index = Index::new().map_err(GitError::from_git2)?;
    for entry in files {
        index.add(entry).map_err(GitError::from_git2)?;
    }
    let mut options = DiffOptions::new();
    options.include_typechange(true).ignore_submodules(true);
    let diff = repo
        .diff_index_to_workdir(Some(&index), Some(&mut options))
        .map_err(GitError::from_git2)?;
    let name = |delta: git2::DiffDelta<'_>| delta.old_file().path_bytes().map(<[u8]>::to_vec);
    Ok(diff.deltas().filter_map(name).collect())
}

/// Whether no file is at [name]. A folder there holds files of other names.
pub(super) fn holds_nothing(workdir: &Path, name: &[u8]) -> bool {
    !holds_a_file(workdir, name)
}

fn holds_a_file(workdir: &Path, name: &[u8]) -> bool {
    let is_file = |name: &[u8]| {
        let path = git_path(name).map(|name| workdir.join(name).symlink_metadata());
        matches!(path, Ok(Ok(metadata)) if !metadata.is_dir())
    };
    is_file(name) && !folders_above(name).any(is_file)
}

fn changed_meanwhile(names: &Names, folder: Option<&Path>) -> GitError {
    let names = names.iter().map(|name| String::from_utf8_lossy(name));
    let names = names.collect::<Vec<_>>();
    let place = folder.map_or(String::new(), |it| format!(" in \"{}\"", it.display()));
    GitError::new(
        GitErrorKind::Conflict,
        format!(
            "another program changed these files{place} during the move: {}. Try again when it has finished",
            quoted(&names)
        ),
    )
}

/// The repository with another folder as its work tree. Attributes, and with
/// them line endings, come from that folder and [entries].
pub(super) fn view_of(
    root: &str,
    folder: &Path,
    entries: &Entries,
) -> Result<Repository, GitError> {
    let view = open_repo(root)?;
    // A checkout reads its index from the disk once more.
    let mut index = Index::open(&folder.with_extension("index")).map_err(GitError::from_git2)?;
    for entry in entries.values() {
        index.add(entry).map_err(GitError::from_git2)?;
    }
    index
        .write()
        .and_then(|()| view.set_workdir(folder, false))
        .and_then(|()| view.set_index(&mut index))
        .map_err(GitError::from_git2)?;
    Ok(view)
}

pub(super) fn path_text(repo: &Repository) -> Result<&str, GitError> {
    workdir(repo)?.to_str().ok_or_else(|| {
        GitError::new(
            GitErrorKind::Internal,
            "the checkout path is not valid UTF-8",
        )
    })
}
