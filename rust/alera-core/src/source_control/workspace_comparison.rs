mod checkout;
mod file_patch;
mod kept_comparisons;
mod memory_objects;
#[cfg(test)]
mod read_hook;
mod stored_objects;
#[cfg(test)]
mod tests;
mod tree_ids;

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::Arc,
};

use git2::{
    Delta, Diff, DiffFile, DiffFindOptions, DiffOptions, Index, IndexEntry, IndexTime, ObjectType,
    Oid, Patch, Repository,
};
use serde::{Deserialize, Serialize};

pub(super) use self::stored_objects::require_stored_commit;

use self::checkout::{
    patch_counts, read_checkout, ComparisonLimits, DroppedFile, LineCounts, COMPARISON_LIMITS,
};
use self::file_patch::{files_changed, patch_text};
use self::kept_comparisons::{kept_comparisons, ComparisonKey, KeptComparison};
use self::memory_objects::{has_object, ComparisonObjects};
use self::stored_objects::store_compared_file;
use super::git_diff_impl::git_diff_render::diff_lines_from_patch;
use super::{
    current_head_commit, git_diff_paths::GitPathContext, git_path, open_repo, GitChangeArea,
    GitChangeEntry, GitChangeStatus, GitDiffFile, GitDiffResult, GitError, GitErrorKind,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorkspaceComparison {
    pub base_ref: Option<String>,
    pub base_oid: String,
    pub head_oid: Option<String>,
    pub head_ref: String,
    pub tree_oid: String,
    pub index_oid: String,
    pub entries: Vec<GitChangeEntry>,
    pub added: u32,
    pub removed: u32,
}

pub fn git_workspace_default_branch(path: String) -> Result<String, GitError> {
    let repo = open_repo(&path)?;
    let remotes = repo.remotes().map_err(GitError::from_git2)?;
    let mut names: Vec<_> = remotes
        .iter()
        .filter_map(|name| name.ok().flatten())
        .collect();
    names.sort_by_key(|name| (*name != "origin", *name));
    for remote in names {
        if let Ok(reference) = repo.find_reference(&format!("refs/remotes/{remote}/HEAD")) {
            if let Some(target) = reference.symbolic_target().ok().flatten() {
                if let Some(branch) = target.strip_prefix(&format!("refs/remotes/{remote}/")) {
                    return Ok(branch.to_string());
                }
            }
        }
    }
    if let Ok(branch) = repo
        .config()
        .and_then(|config| config.get_string("init.defaultBranch"))
    {
        return Ok(branch);
    }
    for branch in ["main", "master"] {
        if repo.find_branch(branch, git2::BranchType::Local).is_ok() {
            return Ok(branch.to_string());
        }
    }
    crate::git::current_branch(&path)
}

#[derive(Clone)]
struct FileSide {
    path: Vec<u8>,
    id: Oid,
    mode: u32,
}

#[derive(Clone)]
struct FileChange {
    status: Delta,
    old: Option<FileSide>,
    new: Option<FileSide>,
    counts: LineCounts,
}

impl FileSide {
    fn new(file: DiffFile<'_>) -> Self {
        Self {
            path: file.path_bytes().unwrap_or_default().to_vec(),
            id: file.id(),
            mode: u32::from(file.mode()),
        }
    }

    fn shown_path(side: Option<&Self>) -> String {
        String::from_utf8_lossy(side.map_or(&[], |side| &side.path)).into_owned()
    }
}

impl FileChange {
    /// The path a person sees for the change.
    fn shown_path(&self) -> String {
        FileSide::shown_path(self.new.as_ref().or(self.old.as_ref()))
    }
}

/// A comparison with what the diff of one file and a commit need from it.
pub(super) struct ComparedWorkspace {
    pub(super) comparison: GitWorkspaceComparison,
    kept: KeptComparison,
    /// The checkout as Git would store it. Some ids exist in no object store.
    index: Index,
}

impl ComparedWorkspace {
    pub(super) fn with_head(path: &str) -> Result<Self, GitError> {
        compare_workspace(path, None, None, COMPARISON_LIMITS)
    }

    /// Writes the compared version of [file] to [repo] and returns what a tree
    /// says about it, or `None` when the checkout does not have it.
    pub(super) fn store_file(
        &self,
        repo: &Repository,
        file: &Path,
    ) -> Result<Option<IndexEntry>, GitError> {
        let Some(entry) = self.index.get_path(file, 0) else {
            return Ok(None);
        };
        store_compared_file(repo, &self.kept, &entry)?;
        Ok(Some(index_entry(&entry.path, entry.mode, entry.id)))
    }
}

/// Compares the checkout, with its untracked files, against a base. It writes
/// nothing to the repository: Git's filters and ignored-file rules apply, but
/// what they produce stays in memory.
pub fn git_workspace_comparison(
    path: String,
    base_ref: Option<String>,
) -> Result<GitWorkspaceComparison, GitError> {
    let compared = compare_workspace(&path, base_ref, None, COMPARISON_LIMITS)?;
    let key = comparison_key(&path, &compared.comparison);
    kept_comparisons().keep(key, compared.kept);
    Ok(compared.comparison)
}

/// Compares with [base_tree], or else with the point where HEAD left [base_ref].
fn compare_workspace(
    path: &str,
    base_ref: Option<String>,
    base_tree: Option<Oid>,
    limits: ComparisonLimits,
) -> Result<ComparedWorkspace, GitError> {
    let objects = ComparisonObjects::open(path)?;
    let repo = objects.repo();
    let head = current_head_commit(repo)?;
    let head_ref = repo
        .head()
        .ok()
        .and_then(|head| head.name().ok().map(str::to_owned))
        .unwrap_or_else(|| {
            repo.find_reference("HEAD")
                .ok()
                .and_then(|head| head.symbolic_target().ok().flatten().map(str::to_owned))
                .unwrap_or_default()
        });
    let base_oid = match (base_tree, head.as_ref(), base_ref.as_deref()) {
        (Some(tree), ..) => tree,
        (_, Some(head), Some(base)) => {
            let commit = repo
                .revparse_single(base)
                .and_then(|object| object.peel_to_commit())
                .map_err(GitError::from_git2)?;
            let oid = repo
                .merge_base(head.id(), commit.id())
                .map_err(GitError::from_git2)?;
            repo.find_commit(oid)
                .and_then(|commit| commit.tree())
                .map_err(GitError::from_git2)?
                .id()
        }
        (_, Some(head), None) => head.tree_id(),
        // Git knows the empty tree without storing it.
        (_, None, _) => Oid::hash_object(ObjectType::Tree, b"").map_err(GitError::from_git2)?,
    };
    let base = repo.find_tree(base_oid).map_err(GitError::from_git2)?;
    let checkout = read_checkout(path, &objects, &base, limits)?;
    let paths = GitPathContext::new(repo, path)?;
    let mut diff = comparison_diff(repo, base_oid, checkout.held_tree, &paths)?;
    let changes = list_changes(&mut diff, &checkout.dropped)?;
    let mut comparison = GitWorkspaceComparison {
        base_ref,
        base_oid: base_oid.to_string(),
        head_oid: head.map(|head| head.id().to_string()),
        head_ref,
        tree_oid: checkout.tree_id.to_string(),
        index_oid: checkout.index_id.to_string(),
        entries: Vec::new(),
        added: 0,
        removed: 0,
    };
    let mut contents = HashMap::new();
    for change in &changes {
        let Some(file_path) = paths.to_workspace_path(&change.shown_path()) else {
            continue;
        };
        let (added, removed) = change.counts.unzip();
        comparison.added = comparison.added.saturating_add(added.unwrap_or(0));
        comparison.removed = comparison.removed.saturating_add(removed.unwrap_or(0));
        comparison.entries.push(GitChangeEntry {
            path: file_path,
            old_path: (change.status == Delta::Renamed)
                .then(|| paths.to_workspace_path(&FileSide::shown_path(change.old.as_ref())))
                .flatten(),
            area: GitChangeArea::Unstaged,
            status: match change.status {
                Delta::Added => GitChangeStatus::Added,
                Delta::Deleted => GitChangeStatus::Deleted,
                Delta::Renamed => GitChangeStatus::Renamed,
                Delta::Copied => GitChangeStatus::Copied,
                _ => GitChangeStatus::Modified,
            },
            added,
            removed,
            is_binary: change.counts.is_none(),
            is_large: false,
            submodule: None,
        });
        let new = change.new.as_ref().map(|new| new.id);
        if let Some(new) = new.filter(|new| checkout.held.contains(new)) {
            contents.insert(new, objects.blob_or_empty(Some(new))?.content().into());
        }
    }
    Ok(ComparedWorkspace {
        comparison,
        kept: KeptComparison {
            changes,
            contents,
            replaced_attributes: checkout.replaced_attributes,
        },
        index: checkout.index,
    })
}

/// Lists the changes of [diff] with the renames libgit2 finds, and the new
/// files it does not know because their content was dropped.
fn list_changes(
    diff: &mut Diff<'_>,
    dropped: &BTreeMap<Vec<u8>, DroppedFile>,
) -> Result<Vec<FileChange>, GitError> {
    diff.find_similar(Some(DiffFindOptions::new().renames(true)))
        .map_err(GitError::from_git2)?;
    let mut changes = Vec::new();
    for (position, delta) in diff.deltas().enumerate() {
        let status = delta.status();
        let new = (status != Delta::Deleted).then(|| FileSide::new(delta.new_file()));
        let known = new.as_ref().and_then(|new| dropped.get(&new.path));
        let counts = match known {
            Some(file) => file.counts,
            None => match Patch::from_diff(diff, position).map_err(GitError::from_git2)? {
                Some(patch) => patch_counts(&patch)?,
                None => Some((0, 0)),
            },
        };
        changes.push(FileChange {
            status,
            old: (status != Delta::Added).then(|| FileSide::new(delta.old_file())),
            new,
            counts,
        });
    }
    let in_diff = changes.len();
    changes.extend(
        dropped
            .iter()
            .filter(|(_, file)| file.is_new)
            .map(|(path, file)| FileChange {
                status: Delta::Added,
                old: None,
                new: Some(FileSide {
                    path: path.clone(),
                    id: file.id,
                    mode: file.mode,
                }),
                counts: file.counts,
            }),
    );
    if changes.len() > in_diff {
        changes.sort_by_cached_key(|change| {
            let side = change.new.as_ref().or(change.old.as_ref());
            side.map(|side| side.path.clone())
        });
    }
    Ok(changes)
}

/// An entry that says only what a tree says.
fn index_entry(path: &[u8], mode: u32, id: Oid) -> IndexEntry {
    IndexEntry {
        ctime: IndexTime::new(0, 0),
        mtime: IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode,
        uid: 0,
        gid: 0,
        file_size: 0,
        id,
        flags: 0,
        flags_extended: 0,
        path: path.to_vec(),
    }
}

fn comparison_key(path: &str, comparison: &GitWorkspaceComparison) -> ComparisonKey {
    ComparisonKey {
        workspace: path.to_string(),
        base_oid: comparison.base_oid.clone(),
        tree_oid: comparison.tree_oid.clone(),
    }
}

fn comparison_diff<'a>(
    repo: &'a Repository,
    base: Oid,
    tree: Oid,
    paths: &GitPathContext,
) -> Result<Diff<'a>, GitError> {
    let base = repo.find_tree(base).map_err(GitError::from_git2)?;
    let tree = repo.find_tree(tree).map_err(GitError::from_git2)?;
    let mut options = DiffOptions::new();
    if !paths.is_workspace_root() {
        options.pathspec(paths.to_repo_path(""));
        options.disable_pathspec_match(true);
    }
    repo.diff_tree_to_tree(Some(&base), Some(&tree), Some(&mut options))
        .map_err(GitError::from_git2)
}

/// The changes [snapshot] listed, from memory or made again. The checkout may
/// only have to be read again when its state is the compared one.
fn find_comparison(
    repo: &Repository,
    path: &str,
    snapshot: &GitWorkspaceComparison,
    paths: &GitPathContext,
) -> Result<Arc<KeptComparison>, GitError> {
    let key = comparison_key(path, snapshot);
    if let Some(kept) = kept_comparisons().find(&key) {
        return Ok(kept);
    }
    let base = parse_oid(&snapshot.base_oid)?;
    let tree = parse_oid(&snapshot.tree_oid)?;
    let kept = if has_object(repo, tree)? {
        // The compared state was committed, or has no changes of its own.
        let objects = ComparisonObjects::open(path)?;
        let mut diff = comparison_diff(objects.repo(), base, tree, paths)?;
        KeptComparison {
            changes: list_changes(&mut diff, &BTreeMap::new())?,
            ..KeptComparison::default()
        }
    } else {
        let compared = compare_workspace(path, None, Some(base), COMPARISON_LIMITS)?;
        if compared.comparison.tree_oid != snapshot.tree_oid {
            return Err(files_changed());
        }
        compared.kept
    };
    Ok(kept_comparisons().keep(key, kept))
}

pub fn git_workspace_comparison_diff(
    path: String,
    snapshot: GitWorkspaceComparison,
    file_path: String,
) -> Result<GitDiffResult, GitError> {
    let repo = open_repo(&path)?;
    let paths = GitPathContext::new(&repo, &path)?;
    let entry = snapshot
        .entries
        .iter()
        .find(|entry| entry.path == file_path)
        .ok_or_else(|| {
            GitError::new(
                GitErrorKind::WorkspaceScope,
                "file is outside the comparison",
            )
        })?;
    let repo_path = paths.to_repo_path(&file_path);
    let kept = find_comparison(&repo, &path, &snapshot, &paths)?;
    let change = kept
        .changes
        .iter()
        .find(|change| change.shown_path() == repo_path);
    let mut lines = Vec::new();
    let mut truncated = false;
    if let Some(change) = change {
        let (patch, is_cut) = patch_text(&path, &kept, change)?;
        (lines, truncated) = diff_lines_from_patch(&String::from_utf8_lossy(&patch));
        truncated |= is_cut;
    }
    Ok(GitDiffResult {
        files: vec![GitDiffFile {
            path: entry.path.clone(),
            old_path: entry.old_path.clone(),
            area: entry.area,
            status: entry.status,
            lines,
            added: entry.added,
            removed: entry.removed,
            is_binary: entry.is_binary,
            is_large: truncated,
            is_gitlink: false,
            truncated,
            line_preview_truncated: truncated,
        }],
        truncated,
    })
}

pub(super) fn parse_oid(value: &str) -> Result<Oid, GitError> {
    Oid::from_str(value).map_err(GitError::from_git2)
}
