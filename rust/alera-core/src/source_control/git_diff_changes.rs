use std::collections::HashMap;

use git2::{Delta, Diff};

use super::{
    change_status_for_delta, delta_path, old_path_for_delta, GitChangeArea, GitChangeStatus,
    GitError,
};

#[derive(Clone)]
pub(super) struct DiffSelection {
    pub(super) path: String,
    pub(super) old_path: Option<String>,
    pub(super) status: GitChangeStatus,
}

/// One change as a person sees it, with the deltas that make it up.
#[derive(Clone)]
pub(super) struct DiffChange {
    pub(super) selection: DiffSelection,
    pub(super) deltas: Vec<usize>,
}

impl DiffChange {
    /// A file that became a link, or the other way around. libgit2 lists it as a
    /// deletion and an addition of the same name.
    pub(super) fn is_type_change(&self) -> bool {
        self.deltas.len() > 1
    }
}

pub(super) fn diff_changes(
    diff: &Diff<'_>,
    area: GitChangeArea,
) -> Result<Vec<DiffChange>, GitError> {
    let mut changes = Vec::<DiffChange>::new();
    // By the exact name: two names that are not UTF-8 can be shown as one text.
    let mut one_sided = HashMap::<Vec<u8>, (Delta, usize)>::new();
    for (index, delta) in diff.deltas().enumerate() {
        let status = delta.status();
        if matches!(status, Delta::Added | Delta::Deleted) {
            let file = if status == Delta::Added {
                delta.new_file()
            } else {
                delta.old_file()
            };
            let name = file.path_bytes().unwrap_or_default().to_vec();
            match one_sided.get(&name) {
                Some((other, change)) if *other != status => {
                    let change = &mut changes[*change];
                    change.selection.status = GitChangeStatus::Modified;
                    change.deltas.push(index);
                    continue;
                }
                _ => one_sided.insert(name, (status, changes.len())),
            };
        }
        changes.push(DiffChange {
            selection: DiffSelection {
                path: delta_path(&delta, false)?,
                old_path: old_path_for_delta(&delta)?,
                status: change_status_for_delta(status, area),
            },
            deltas: vec![index],
        });
    }
    Ok(changes)
}

/// Finds the change of [path]. The source of a rename finds the rename, but
/// only when nothing took that name again.
pub(super) fn find_change<'a>(changes: &'a [DiffChange], path: &str) -> Option<&'a DiffChange> {
    let own = changes.iter().find(|change| change.selection.path == path);
    own.or_else(|| find_rename_from(changes, path))
}

pub(super) fn find_rename_from<'a>(
    changes: &'a [DiffChange],
    old_path: &str,
) -> Option<&'a DiffChange> {
    changes.iter().find(|change| {
        change.selection.status == GitChangeStatus::Renamed
            && change.selection.old_path.as_deref() == Some(old_path)
    })
}

/// The deltas that show [selection] in a diff that is limited to its paths. The
/// diff has the deletion of a name that was taken again, also when the whole
/// diff has it as the source of a rename.
pub(super) fn deltas_for_selection(
    diff: &Diff<'_>,
    selection: &DiffSelection,
) -> Result<Vec<usize>, GitError> {
    let mut deltas = Vec::new();
    for (index, delta) in diff.deltas().enumerate() {
        let hidden = matches!(
            (selection.status, delta.status()),
            (GitChangeStatus::Added, Delta::Deleted) | (GitChangeStatus::Deleted, Delta::Added)
        );
        if !hidden && delta_path(&delta, false)? == selection.path {
            deltas.push(index);
        }
    }
    Ok(deltas)
}
