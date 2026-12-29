use std::collections::HashMap;

use git2::{Commit, Oid, Repository, Tree};

use super::super::git_diff_paths::normalize_repo_path;
use super::super::GitError;

const MODE_TYPE: i32 = 0o170000;
const TREE_MODE: i32 = 0o040000;

/// Tells which commits changed a file inside the workspace folder. It reads the
/// trees on the way to the folder, and goes into the folder only where its id
/// differs, so a commit elsewhere costs only those few trees.
pub(super) struct WorkspaceFolder {
    /// As `GitPathContext` shows it: a name that is not UTF-8 is lossy text.
    names: Vec<String>,
}

struct Entry {
    name: Vec<u8>,
    mode: i32,
    id: Oid,
}

impl Entry {
    fn is_tree(&self) -> bool {
        self.mode & MODE_TYPE == TREE_MODE
    }
}

impl WorkspaceFolder {
    pub(super) fn new(repo_path: &str) -> Self {
        Self {
            names: repo_path.split('/').map(ToString::to_string).collect(),
        }
    }

    /// Compares with the first parent only, also for a merge. The folder itself
    /// does not count when it is a file, a link or a submodule.
    pub(super) fn changed_by(
        &self,
        repo: &Repository,
        commit: &Commit<'_>,
    ) -> Result<bool, GitError> {
        let parent = match commit.parent_id(0) {
            Ok(id) => Some(repo.find_commit(id).map_err(GitError::from_git2)?),
            Err(_) => None,
        };
        let old_tree = parent.map(|parent| parent.tree_id());
        if old_tree == Some(commit.tree_id()) {
            return Ok(false);
        }
        let mut new = Vec::new();
        self.find(repo, commit.tree_id(), 0, &[], &mut new)?;
        let mut old = Vec::new();
        if let Some(old_tree) = old_tree {
            self.find(repo, old_tree, 0, &[], &mut old)?;
        }
        files_differ(repo, old, new)
    }

    /// Collects what the tree holds for the folder. Lossy text can show two
    /// folders under one name, and all of them count as the workspace.
    fn find(
        &self,
        repo: &Repository,
        tree: Oid,
        depth: usize,
        parent: &[u8],
        found: &mut Vec<Entry>,
    ) -> Result<(), GitError> {
        let tree = read_tree(repo, tree)?;
        let name = self.names[depth].as_str();
        // Windows reads a backslash inside a stored name as a separator.
        let any_name_can_match = name.contains(char::REPLACEMENT_CHARACTER)
            || (cfg!(windows) && tree.iter().any(|entry| entry.name_bytes().contains(&b'\\')));
        if !any_name_can_match {
            return match tree.get_name_bytes(name.as_bytes()) {
                Some(entry) => self.follow(repo, &entry, depth + 1, parent, found),
                None => Ok(()),
            };
        }
        for entry in tree.iter() {
            if let Some(depth) = self.depth_after(depth, entry.name_bytes()) {
                self.follow(repo, &entry, depth, parent, found)?;
            }
        }
        Ok(())
    }

    /// How many names of the folder are matched after this one, or `None` when
    /// it leads elsewhere. One more than there are is a path inside the folder.
    fn depth_after(&self, mut depth: usize, name: &[u8]) -> Option<usize> {
        let shown = normalize_repo_path(&String::from_utf8_lossy(name));
        for part in shown.split('/') {
            match self.names.get(depth) {
                Some(name) if name == part => depth += 1,
                Some(_) => return None,
                None => return Some(depth + 1),
            }
        }
        Some(depth)
    }

    fn follow(
        &self,
        repo: &Repository,
        entry: &git2::TreeEntry<'_>,
        depth: usize,
        parent: &[u8],
        found: &mut Vec<Entry>,
    ) -> Result<(), GitError> {
        let entry = Entry {
            name: [parent, entry.name_bytes()].join(&b'/'),
            mode: entry.filemode_raw(),
            id: entry.id(),
        };
        if depth > self.names.len() || (depth == self.names.len() && entry.is_tree()) {
            found.push(entry);
        } else if entry.is_tree() {
            self.find(repo, entry.id, depth, &entry.name, found)?;
        }
        Ok(())
    }
}

/// Whether a tree diff would list a file. Two trees can differ without one:
/// Git shows no empty folder.
fn files_differ(
    repo: &Repository,
    mut old: Vec<Entry>,
    mut new: Vec<Entry>,
) -> Result<bool, GitError> {
    let mut changed_trees = Vec::new();
    loop {
        if list_changed_trees(&old, &new, &mut changed_trees) {
            return Ok(true);
        }
        let Some((old_tree, new_tree)) = changed_trees.pop() else {
            return Ok(false);
        };
        old = entries(repo, old_tree)?;
        new = entries(repo, new_tree)?;
    }
}

/// Returns true at the first changed file, and lists the folders to look into.
fn list_changed_trees(
    old: &[Entry],
    new: &[Entry],
    changed_trees: &mut Vec<(Option<Oid>, Option<Oid>)>,
) -> bool {
    let mut only_old: HashMap<&[u8], &Entry> = old
        .iter()
        .map(|entry| (entry.name.as_slice(), entry))
        .collect();
    for entry in new {
        match only_old.remove(entry.name.as_slice()) {
            Some(before) if before.id == entry.id && before.mode == entry.mode => {}
            // The mode of a folder is not a change that Git shows.
            Some(before) if before.is_tree() && entry.is_tree() => {
                if before.id != entry.id {
                    changed_trees.push((Some(before.id), Some(entry.id)));
                }
            }
            None if entry.is_tree() => changed_trees.push((None, Some(entry.id))),
            _ => return true,
        }
    }
    for entry in only_old.into_values() {
        if !entry.is_tree() {
            return true;
        }
        changed_trees.push((Some(entry.id), None));
    }
    false
}

fn entries(repo: &Repository, tree: Option<Oid>) -> Result<Vec<Entry>, GitError> {
    let Some(tree) = tree else {
        return Ok(Vec::new());
    };
    Ok(read_tree(repo, tree)?
        .iter()
        .map(|entry| Entry {
            name: entry.name_bytes().to_vec(),
            mode: entry.filemode_raw(),
            id: entry.id(),
        })
        .collect())
}

fn read_tree(repo: &Repository, id: Oid) -> Result<Tree<'_>, GitError> {
    #[cfg(test)]
    TREES_READ.set(TREES_READ.get() + 1);
    repo.find_tree(id).map_err(GitError::from_git2)
}

#[cfg(test)]
thread_local! {
    static TREES_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
#[path = "workspace_folder_changes_tests.rs"]
mod workspace_folder_changes_tests;
