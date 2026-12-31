use git2::{Diff, DiffFormat, DiffLine, DiffLineType, Patch};

use super::{GitDiffLine, GitDiffLineKind, GitError};

pub(super) const MAX_DIFF_PATCH_BYTES: usize = 512 * 1024;

pub(super) const MAX_DIFF_PREVIEW_LINES: usize = 5000;

pub(super) struct RenderedDiff {
    pub(super) lines: Vec<GitDiffLine>,
    pub(super) added: u32,
    pub(super) removed: u32,
    pub(super) is_binary: bool,
    pub(super) truncated: bool,
    pub(super) line_preview_truncated: bool,
}

/// Builds the bounded preview of one file from the lines libgit2 prints for it.
#[derive(Default)]
struct DiffRenderer {
    lines: Vec<GitDiffLine>,
    preview_bytes: usize,
    added: u32,
    removed: u32,
    is_binary: bool,
    truncated: bool,
    line_preview_truncated: bool,
}

impl DiffRenderer {
    fn push(&mut self, line: &DiffLine<'_>) {
        match line.origin_value() {
            DiffLineType::Addition => self.added = self.added.saturating_add(line.num_lines()),
            DiffLineType::Deletion => self.removed = self.removed.saturating_add(line.num_lines()),
            DiffLineType::Binary => self.is_binary = true,
            _ => {}
        }
        if self.line_preview_truncated || self.truncated {
            return;
        }
        if self.preview_bytes >= MAX_DIFF_PATCH_BYTES {
            self.truncated = true;
            return;
        }
        let content = String::from_utf8_lossy(line.content());
        let (mut text, kind) = match line.origin_value() {
            DiffLineType::Context
            | DiffLineType::Addition
            | DiffLineType::Deletion
            | DiffLineType::ContextEOFNL
            | DiffLineType::AddEOFNL
            | DiffLineType::DeleteEOFNL => {
                let mut text = String::new();
                text.push(line.origin());
                text.push_str(content.trim_end_matches('\n'));
                (text, kind_for_line(line.origin_value()))
            }
            DiffLineType::FileHeader | DiffLineType::HunkHeader | DiffLineType::Binary => (
                content.trim_end_matches('\n').to_string(),
                kind_for_line(line.origin_value()),
            ),
        };
        let line_bytes = text.len().saturating_add(1);
        if self.preview_bytes.saturating_add(line_bytes) > MAX_DIFF_PATCH_BYTES {
            let remaining = MAX_DIFF_PATCH_BYTES.saturating_sub(self.preview_bytes);
            truncate_to_char_boundary(&mut text, remaining);
            self.truncated = true;
        }
        if !text.is_empty() {
            if self.lines.len() >= MAX_DIFF_PREVIEW_LINES {
                self.line_preview_truncated = true;
                return;
            }
            self.preview_bytes = self
                .preview_bytes
                .saturating_add(text.len().saturating_add(1));
            self.lines.push(GitDiffLine { text, kind });
        }
    }

    fn finish(self, printed: Result<(), git2::Error>) -> Result<RenderedDiff, GitError> {
        match printed {
            Ok(()) => {}
            Err(_) if self.truncated || self.line_preview_truncated => {}
            Err(error) => return Err(GitError::from_git2(error)),
        }
        Ok(RenderedDiff {
            lines: self.lines,
            added: self.added,
            removed: self.removed,
            is_binary: self.is_binary,
            truncated: self.truncated,
            line_preview_truncated: self.line_preview_truncated,
        })
    }
}

/// Prints the whole diff to find one path, so it only suits a diff that is
/// already limited to that path. Use [`render_diff_deltas`] for many files.
pub(super) fn render_diff_for_path(
    diff: &mut Diff<'_>,
    repo_path: &str,
) -> Result<RenderedDiff, GitError> {
    render_diff_where(diff, |delta| delta_matches_repo_path(delta, repo_path))
}

pub(super) fn render_diff_where(
    diff: &mut Diff<'_>,
    is_shown: impl Fn(&git2::DiffDelta<'_>) -> bool,
) -> Result<RenderedDiff, GitError> {
    let mut renderer = DiffRenderer::default();
    let printed = diff.print(DiffFormat::Patch, |delta, _hunk, line| {
        if is_shown(&delta) {
            renderer.push(&line);
        }
        true
    });
    renderer.finish(printed)
}

/// Renders the deltas at `indexes` as one file and loads no other delta.
pub(super) fn render_diff_deltas(
    diff: &Diff<'_>,
    indexes: &[usize],
) -> Result<RenderedDiff, GitError> {
    let mut renderer = DiffRenderer::default();
    let printed = indexes.iter().try_for_each(|index| {
        #[cfg(test)]
        LOADED_DELTAS.with(|count| count.set(count.get() + 1));
        match Patch::from_diff(diff, *index)? {
            Some(mut patch) => patch.print(&mut |_delta, _hunk, line| {
                renderer.push(&line);
                true
            }),
            None => Ok(()),
        }
    });
    renderer.finish(printed)
}

#[cfg(test)]
thread_local! {
    pub(super) static LOADED_DELTAS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn delta_matches_repo_path(delta: &git2::DiffDelta<'_>, repo_path: &str) -> bool {
    delta
        .new_file()
        .path()
        .or_else(|| delta.old_file().path())
        .is_some_and(|path| path.to_string_lossy() == repo_path)
}

pub(super) fn truncate_to_char_boundary(value: &mut String, max_bytes: usize) -> bool {
    if value.len() <= max_bytes {
        return false;
    }
    let mut boundary = max_bytes.min(value.len());
    while boundary > 0 && !value.is_char_boundary(boundary) {
        boundary -= 1;
    }
    value.truncate(boundary);
    true
}

pub(super) fn diff_lines_byte_len(lines: &[GitDiffLine]) -> usize {
    lines
        .iter()
        .map(|line| line.text.len().saturating_add(1))
        .sum()
}

pub(super) fn truncate_diff_lines_to_bytes(lines: &mut Vec<GitDiffLine>, max_bytes: usize) -> bool {
    let mut used = 0usize;
    let mut keep = 0usize;
    for line in lines.iter_mut() {
        let line_bytes = line.text.len().saturating_add(1);
        if used.saturating_add(line_bytes) <= max_bytes {
            used = used.saturating_add(line_bytes);
            keep += 1;
            continue;
        }
        let remaining = max_bytes.saturating_sub(used);
        if remaining > 0 {
            truncate_to_char_boundary(&mut line.text, remaining);
            if !line.text.is_empty() {
                keep += 1;
            }
        }
        lines.truncate(keep);
        return true;
    }
    false
}

pub(crate) fn diff_lines_from_patch(patch: &str) -> (Vec<GitDiffLine>, bool) {
    let mut lines = Vec::new();
    let mut truncated = false;
    for text in patch.lines() {
        if lines.len() >= MAX_DIFF_PREVIEW_LINES {
            truncated = true;
            break;
        }
        lines.push(GitDiffLine {
            text: text.to_string(),
            kind: kind_for_text(text),
        });
    }
    (lines, truncated)
}

fn kind_for_line(line_type: DiffLineType) -> GitDiffLineKind {
    match line_type {
        DiffLineType::Addition | DiffLineType::AddEOFNL => GitDiffLineKind::Addition,
        DiffLineType::Deletion | DiffLineType::DeleteEOFNL => GitDiffLineKind::Deletion,
        DiffLineType::HunkHeader => GitDiffLineKind::Hunk,
        DiffLineType::FileHeader | DiffLineType::Binary => GitDiffLineKind::Header,
        _ => GitDiffLineKind::Context,
    }
}

fn kind_for_text(text: &str) -> GitDiffLineKind {
    if text.starts_with("@@") {
        GitDiffLineKind::Hunk
    } else if text.starts_with("diff --git")
        || text.starts_with("index ")
        || text.starts_with("--- ")
        || text.starts_with("+++ ")
        || text.starts_with("new file mode ")
        || text.starts_with("deleted file mode ")
        || text.starts_with("rename from ")
        || text.starts_with("rename to ")
        || text.starts_with("similarity index ")
    {
        GitDiffLineKind::Header
    } else if text.starts_with('+') {
        GitDiffLineKind::Addition
    } else if text.starts_with('-') {
        GitDiffLineKind::Deletion
    } else {
        GitDiffLineKind::Context
    }
}
