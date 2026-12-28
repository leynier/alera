//! Files that leave a checkout while other programs may write to it. Each one is
//! moved into Git's own folder and its committed version takes its place at once.
//! Nothing is deleted before all of them were compared there, and no step writes
//! over a file: until the end everything can go back.

use std::io::ErrorKind;

use super::super::working_tree_removal::removable_path;
use super::*;

pub(super) struct SwappedFiles<'a> {
    workdir: &'a Path,
    folder: PathBuf,
    /// In the order they were done.
    steps: Vec<Step>,
}

enum Step {
    Taken(Vec<u8>),
    Placed(Vec<u8>),
    Folder(Vec<u8>),
    /// An empty folder that was in the place of a committed file.
    NoFolder(Vec<u8>),
}

impl<'a> SwappedFiles<'a> {
    /// [folder] must be on the disk and hold the committed files in `base`.
    pub(super) fn new(workdir: &'a Path, folder: PathBuf) -> Self {
        Self {
            workdir,
            folder,
            steps: Vec::new(),
        }
    }

    pub(super) fn taken_folder(&self) -> PathBuf {
        self.folder.join("taken")
    }

    fn place(&self, name: &[u8]) -> Result<PathBuf, GitError> {
        Ok(self.workdir.join(git_path(name)?))
    }

    fn inside(&self, part: &str, name: &[u8]) -> Result<PathBuf, GitError> {
        let path = self.folder.join(part).join(git_path(name)?);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(GitError::from_io)?;
        }
        Ok(path)
    }

    /// Moves the file called [name] out of the checkout.
    pub(super) fn take(&mut self, root: &str, name: &[u8]) -> Result<(), GitError> {
        let to = self.inside("taken", name)?;
        let gone = || std::io::Error::from(ErrorKind::NotFound);
        let from = removable_path(root, name)?.ok_or_else(|| GitError::from_io(gone()));
        from.and_then(|from| move_file(&from, &to).map_err(GitError::from_io))
            .map_err(|error| {
                let name = String::from_utf8_lossy(name);
                GitError::new(
                    GitErrorKind::Conflict,
                    format!("\"{name}\" could not be moved: {}", error.context),
                )
            })?;
        self.steps.push(Step::Taken(name.to_vec()));
        Ok(())
    }

    /// Gives [name] its committed content. A file that another program wrote there
    /// in the meantime stays.
    pub(super) fn put_committed(&mut self, name: &[u8]) -> Result<(), GitError> {
        for folder in folders_above(name) {
            self.make_folder(folder)?;
        }
        let to = self.place(name)?;
        self.remove_empty_folder(name)?;
        if place_new(&self.inside("base", name)?, &to).map_err(GitError::from_io)? {
            self.steps.push(Step::Placed(name.to_vec()));
        }
        Ok(())
    }

    /// Makes a folder and those above it, where there are none.
    pub(super) fn put_folder(&mut self, name: &[u8]) -> Result<(), GitError> {
        folders_above(name)
            .chain([name])
            .try_for_each(|folder| self.make_folder(folder))
    }

    fn make_folder(&mut self, name: &[u8]) -> Result<(), GitError> {
        match std::fs::create_dir(self.place(name)?) {
            Ok(()) => self.steps.push(Step::Folder(name.to_vec())),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(GitError::from_io(error)),
        }
        Ok(())
    }

    fn remove_empty_folder(&mut self, name: &[u8]) -> Result<(), GitError> {
        let place = self.place(name)?;
        if !place.symlink_metadata().is_ok_and(|it| it.is_dir()) {
            return Ok(());
        }
        for entry in std::fs::read_dir(&place).map_err(GitError::from_io)? {
            let entry = entry.map_err(GitError::from_io)?;
            self.remove_empty_folder(&child_name(name, entry.file_name().as_encoded_bytes()))?;
        }
        // One with files in it stays.
        if std::fs::remove_dir(place).is_ok() {
            self.steps.push(Step::NoFolder(name.to_vec()));
        }
        Ok(())
    }

    /// Removes the folders that are empty without the files taken from them.
    pub(super) fn remove_empty_folders(&self) -> Result<(), GitError> {
        let mut folders = BTreeSet::new();
        for step in &self.steps {
            if let Step::Taken(name) = step {
                folders.extend(folders_above(name));
            }
        }
        // From the inside out.
        for folder in folders.into_iter().rev() {
            let _ = std::fs::remove_dir(self.place(folder)?);
        }
        Ok(())
    }

    /// Undoes every step and returns the files that could not go back, because
    /// another program wrote to their place. [committed] holds the committed
    /// files once more, to tell those from new content.
    pub(super) fn put_back(&self, committed: &Path) -> Vec<String> {
        let mut kept = Vec::new();
        for step in self.steps.iter().rev() {
            reached(During::PuttingBack);
            let (Step::Taken(name)
            | Step::Placed(name)
            | Step::Folder(name)
            | Step::NoFolder(name)) = step;
            let is_undone = match step {
                Step::Taken(name) => self.undo_take(name),
                Step::Placed(name) => self.undo_put(name, committed),
                Step::NoFolder(name) => self.place(name).map(|place| {
                    let _ = std::fs::create_dir(place);
                    true
                }),
                Step::Folder(name) => self.place(name).map(|place| {
                    let _ = std::fs::remove_dir(place);
                    true
                }),
            };
            if !is_undone.unwrap_or(false) {
                kept.push(String::from_utf8_lossy(name).into_owned());
            }
        }
        kept.sort();
        kept.dedup();
        kept
    }

    fn undo_take(&self, name: &[u8]) -> Result<bool, GitError> {
        let (from, to) = (self.inside("taken", name)?, self.place(name)?);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(GitError::from_io)?;
        }
        let is_back = place_new(&from, &to).map_err(GitError::from_io)?;
        if is_back {
            std::fs::remove_file(from).map_err(GitError::from_io)?;
        }
        Ok(is_back)
    }

    fn undo_put(&self, name: &[u8], committed: &Path) -> Result<bool, GitError> {
        let (place, aside) = (self.place(name)?, self.inside("undone", name)?);
        match move_file(&place, &aside) {
            Ok(()) => {}
            // Another program took the file away.
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(GitError::from_io(error)),
        }
        if !is_same_file(&committed.join(git_path(name)?), &aside).unwrap_or(false) {
            // New content stays where it was written.
            return place_new(&aside, &place).map_err(GitError::from_io);
        }
        Ok(true)
    }
}

fn is_same_file(one: &Path, other: &Path) -> std::io::Result<bool> {
    let kinds = (one.symlink_metadata()?, other.symlink_metadata()?);
    if kinds.0.is_symlink() || kinds.1.is_symlink() {
        return Ok(kinds.0.is_symlink()
            && kinds.1.is_symlink()
            && std::fs::read_link(one)? == std::fs::read_link(other)?);
    }
    Ok(kinds.0.permissions() == kinds.1.permissions()
        && kinds.0.len() == kinds.1.len()
        && std::fs::read(one)? == std::fs::read(other)?)
}

/// Moves a file to a free place, also when that is on another disk.
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::rename(from, to) {
        Err(error) if error.kind() == ErrorKind::CrossesDevices => {}
        result => return result,
    }
    let state = || {
        let metadata = from.symlink_metadata()?;
        std::io::Result::Ok((metadata.len(), metadata.modified()?))
    };
    let before = state()?;
    copy_new(from, to)?;
    let result = match state()? == before {
        true => std::fs::remove_file(from),
        false => Err(std::io::Error::other("another program is writing to it")),
    };
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

/// Puts [from] at [to] as well, or answers `false` when something is there. The
/// check and the write are one step, so nothing is written over.
fn place_new(from: &Path, to: &Path) -> std::io::Result<bool> {
    let result = std::fs::hard_link(from, to).or_else(|error| match error.kind() {
        ErrorKind::AlreadyExists | ErrorKind::NotFound => Err(error),
        // Another disk, or one without hard links.
        _ => copy_new(from, to),
    });
    match result {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error),
    }
}

fn copy_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let metadata = from.symlink_metadata()?;
    if metadata.is_symlink() {
        return copy_link(from, to);
    }
    let mut source = std::fs::File::open(from)?;
    let mut target = std::fs::File::create_new(to)?;
    let result = std::io::copy(&mut source, &mut target)
        .and_then(|_| std::fs::set_permissions(to, metadata.permissions()));
    if result.is_err() {
        let _ = std::fs::remove_file(to);
    }
    result
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
}

#[cfg(windows)]
fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    let target = std::fs::read_link(from)?;
    match from.is_dir() {
        true => std::os::windows::fs::symlink_dir(target, to),
        false => std::os::windows::fs::symlink_file(target, to),
    }
}
