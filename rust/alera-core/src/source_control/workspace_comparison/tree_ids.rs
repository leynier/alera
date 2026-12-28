//! Tree objects of a list of files, without asking the object store for them.
//!
//! libgit2 refuses to write a tree with a file it cannot find, and a comparison
//! does not hold the content of large files. The format is Git's own.

use git2::Oid;

use super::GitError;

const TREE_MODE: u32 = 0o040000;

struct TreeEntry {
    name: Vec<u8>,
    mode: u32,
    id: Oid,
}

/// Calls [store] with every tree of [files], a folder before the one that
/// contains it, and returns the id of the root. The files are paths, modes and
/// ids, sorted by path as in an index.
pub(super) fn tree_of(
    files: impl Iterator<Item = (Vec<u8>, u32, Oid)>,
    mut store: impl FnMut(&[u8]) -> Result<Oid, GitError>,
) -> Result<Oid, GitError> {
    // The folder that is open at each depth. It is complete as soon as a path
    // outside it follows.
    let mut open: Vec<(Vec<u8>, Vec<TreeEntry>)> = vec![(Vec::new(), Vec::new())];
    for (path, mode, id) in files {
        let mut parts = path.split(|byte| *byte == b'/').collect::<Vec<_>>();
        let name = parts.pop().unwrap_or_default();
        let shared = open[1..]
            .iter()
            .zip(&parts)
            .take_while(|((folder, _), part)| folder.as_slice() == **part)
            .count();
        while open.len() > shared + 1 {
            close_folder(&mut open, &mut store)?;
        }
        for part in &parts[shared..] {
            open.push((part.to_vec(), Vec::new()));
        }
        push_entry(&mut open, name.to_vec(), mode, id);
    }
    while open.len() > 1 {
        close_folder(&mut open, &mut store)?;
    }
    let (_, entries) = open.remove(0);
    store(&serialize_tree(entries))
}

fn close_folder(
    open: &mut Vec<(Vec<u8>, Vec<TreeEntry>)>,
    store: &mut impl FnMut(&[u8]) -> Result<Oid, GitError>,
) -> Result<(), GitError> {
    if let Some((name, entries)) = open.pop() {
        let id = store(&serialize_tree(entries))?;
        push_entry(open, name, TREE_MODE, id);
    }
    Ok(())
}

fn push_entry(open: &mut [(Vec<u8>, Vec<TreeEntry>)], name: Vec<u8>, mode: u32, id: Oid) {
    if let Some((_, entries)) = open.last_mut() {
        entries.push(TreeEntry { name, mode, id });
    }
}

fn serialize_tree(mut entries: Vec<TreeEntry>) -> Vec<u8> {
    // Git orders a folder as if its name ended with a slash.
    entries.sort_by(|a, b| sort_name(a).cmp(sort_name(b)));
    let mut tree = Vec::with_capacity(entries.len() * 48);
    for entry in entries {
        tree.extend_from_slice(format!("{:o} ", entry.mode).as_bytes());
        tree.extend_from_slice(&entry.name);
        tree.push(0);
        tree.extend_from_slice(entry.id.as_bytes());
    }
    tree
}

fn sort_name(entry: &TreeEntry) -> impl Iterator<Item = &u8> {
    let slash: &[u8] = if entry.mode == TREE_MODE { b"/" } else { b"" };
    entry.name.iter().chain(slash)
}
