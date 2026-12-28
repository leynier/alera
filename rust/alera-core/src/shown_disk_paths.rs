//! Disk entries by the text a client shows for them.
//!
//! A name that is not valid UTF-8 is shown with U+FFFD in place of the bad
//! bytes. The same text can be the real name of another entry or stand for
//! several, so it must be looked up before anything opens or changes a file.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};

/// Every path below [root] that is shown as [wanted], one text per folder.
pub(crate) fn disk_paths_shown_as(root: &Path, wanted: &[&str]) -> io::Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    collect(root, Path::new(""), wanted, &mut paths)?;
    Ok(paths)
}

fn collect(
    root: &Path,
    parent: &Path,
    wanted: &[&str],
    paths: &mut BTreeSet<PathBuf>,
) -> io::Result<()> {
    let Some((name, rest)) = wanted.split_first() else {
        return Ok(());
    };
    let entries = match std::fs::read_dir(root.join(parent)) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let file_name = entry?.file_name();
        if file_name.to_string_lossy() != *name {
            continue;
        }
        let path = parent.join(file_name);
        if rest.is_empty() {
            paths.insert(path);
        } else if root.join(&path).is_dir() {
            collect(root, &path, rest, paths)?;
        }
    }
    Ok(())
}

/// The path below [root] that [text] means, or [text] itself when nothing on
/// disk is shown that way. `None` means that several entries are.
pub(crate) fn exact_disk_path(root: &Path, text: &Path) -> io::Result<Option<PathBuf>> {
    let wanted = text
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>();
    if !wanted
        .iter()
        .any(|name| name.contains(char::REPLACEMENT_CHARACTER))
    {
        return Ok(Some(text.to_path_buf()));
    }
    let mut paths = disk_paths_shown_as(root, &wanted)?;
    let path = paths.pop_first().unwrap_or_else(|| text.to_path_buf());
    Ok(paths.is_empty().then_some(path))
}

/// Why nothing was done for a text that several entries are shown as.
pub(crate) fn ambiguous_name_message(text: &str) -> String {
    format!(
        "More than one item is shown as \"{text}\" because a name is not valid UTF-8, so Alera cannot tell which one you mean. Rename one of them in a terminal first."
    )
}

/// Whether a folder above [relative] is a link, so the entry lies elsewhere.
pub(crate) fn passes_a_link(root: &Path, relative: &Path) -> bool {
    relative
        .ancestors()
        .skip(1)
        .filter(|folder| !folder.as_os_str().is_empty())
        .any(|folder| std::fs::symlink_metadata(root.join(folder)).is_ok_and(|it| it.is_symlink()))
}
