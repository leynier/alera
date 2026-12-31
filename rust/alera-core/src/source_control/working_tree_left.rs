//! What an action did not change, and why.

use std::collections::BTreeMap;

use super::*;

pub(super) enum LeftReason {
    /// Git could take the name for another file.
    OtherFile,
    /// Another repository or a linked worktree. Its files, changes and commits
    /// are not changes of this one.
    Repository,
    /// Its old name is outside the workspace, so it cannot go back.
    MovedIn,
    /// Files that the request does not name stand where it has to come back.
    Occupied,
    /// The last commit has a folder, a link or a file in the place of something
    /// else that is staged. A checkout of libgit2 then does not write that.
    CommittedKind,
    /// These have to be staged or unstaged before it.
    After(Vec<String>),
}

pub(super) struct LeftChange {
    pub(super) name: String,
    pub(super) reason: LeftReason,
}

/// The error for what was left. [first_step] is the verb of the action for
/// [LeftReason::After].
pub(super) fn left_error(left: &[LeftChange], first_step: &str, rest_is_done: bool) -> GitError {
    let mut other_files = Vec::new();
    let mut repositories = Vec::new();
    let mut moved_in = Vec::new();
    let mut occupied = Vec::new();
    let mut committed_kinds = Vec::new();
    let mut after = BTreeMap::<&[String], Vec<&str>>::new();
    for change in left {
        match &change.reason {
            LeftReason::OtherFile => other_files.push(change.name.as_str()),
            LeftReason::Repository => repositories.push(change.name.as_str()),
            LeftReason::MovedIn => moved_in.push(change.name.as_str()),
            LeftReason::Occupied => occupied.push(change.name.as_str()),
            LeftReason::CommittedKind => committed_kinds.push(change.name.as_str()),
            LeftReason::After(first) => after.entry(first).or_default().push(&change.name),
        }
    }
    let mut sentences = Vec::new();
    if !other_files.is_empty() {
        sentences.push(other_files_text(&other_files));
    }
    if !repositories.is_empty() {
        sentences.push(format!(
            "Kept, because it is a repository of its own with its own files and history: {}.",
            quoted(&repositories)
        ));
    }
    if !moved_in.is_empty() {
        sentences.push(format!(
            "Kept, because its old name is outside this workspace: {}. Discard it from the folder that holds both names.",
            quoted(&moved_in)
        ));
    }
    if !occupied.is_empty() {
        sentences.push(format!(
            "Not discarded, because other files take its place: {}. Move those files or discard them first.",
            quoted(&occupied)
        ));
    }
    if !committed_kinds.is_empty() {
        sentences.push(format!(
            "Kept, because the last commit has something else in its place, a folder, a link or a file: {}. Commit the staged content first, then discard the later changes.",
            quoted(&committed_kinds)
        ));
    }
    for (first, names) in after {
        let first = quoted(first);
        let what = if first_step == "Stage" {
            "deleted"
        } else {
            "staged"
        };
        sentences.push(format!(
            "{} takes the place of {first}, which is {what}. {first_step} {first} first.",
            quoted(&names)
        ));
    }
    sentences.push(match rest_is_done {
        true => "The other changes were handled.".to_string(),
        false => "Nothing was changed.".to_string(),
    });
    GitError::new(GitErrorKind::Conflict, sentences.join(" "))
}

/// The error for files an action cannot reach by their exact name.
pub(super) fn left_unchanged(names: &[String]) -> GitError {
    GitError::new(GitErrorKind::Conflict, other_files_text(names))
}

fn other_files_text(names: &[impl AsRef<str>]) -> String {
    format!(
        "Not changed, because the action could also reach another file: {}. Use Git in a terminal for this.",
        quoted(names)
    )
}

pub(crate) fn quoted(names: &[impl AsRef<str>]) -> String {
    names
        .iter()
        .map(|name| format!("\"{}\"", name.as_ref()))
        .collect::<Vec<_>>()
        .join(", ")
}
