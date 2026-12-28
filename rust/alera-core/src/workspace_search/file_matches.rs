//! Reads one file and finds its matches. Runs on the searching thread and on
//! its helper threads alike.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use grep_matcher::Matcher;
use grep_regex::RegexMatcher;

use super::compile::CompiledSearch;
use super::engine::ensure_not_cancelled;
use super::paths::{content_token, safe_regular_file_metadata};
use super::{
    WorkspaceSearchError, WorkspaceSearchErrorKind, WorkspaceSearchMatch, MAX_LINE_CONTENT_LENGTH,
    MAX_MATCHES_PER_FILE, MAX_TEXT_FILE_BYTES,
};

/// Bytes read between two looks at the cancellation.
pub(super) const READ_CHUNK_BYTES: usize = 256 * 1024;

/// A file the walk selected, with its position among all the walked entries.
pub(super) struct Candidate {
    pub(super) path: PathBuf,
    pub(super) relative_path: String,
    pub(super) entry: u64,
}

pub(super) struct FileMatches {
    pub(super) relative_path: String,
    pub(super) content_token: String,
    pub(super) matches: Vec<WorkspaceSearchMatch>,
    /// The file has a match beyond the last one kept.
    pub(super) has_more_matches: bool,
    /// The file has a line after the one with the last match kept.
    pub(super) has_later_line: bool,
}

/// `None` is a file that is skipped or has no match.
pub(super) type FileOutcome = Result<Option<FileMatches>, WorkspaceSearchError>;

/// What every thread of one search shares.
pub(super) struct FileScan<'a, F> {
    pub(super) compiled: &'a CompiledSearch,
    pub(super) omit_lines: bool,
    pub(super) cancellation: Option<&'a AtomicBool>,
    /// Set once the result is complete, so read-ahead nobody needs stops.
    pub(super) ended: &'a AtomicBool,
    /// Called with each file before it is opened. Only tests observe it.
    pub(super) observe: &'a F,
}

impl<F> FileScan<'_, F> {
    fn ensure_running(&self) -> Result<(), WorkspaceSearchError> {
        ensure_not_cancelled(self.cancellation)?;
        ensure_not_cancelled(Some(self.ended))
    }
}

/// One thread's matcher and read buffer. The buffer is the only file content
/// a thread holds: at most `MAX_TEXT_FILE_BYTES` plus one read chunk.
pub(super) struct FileSearcher<'a, F> {
    scan: &'a FileScan<'a, F>,
    matcher: RegexMatcher,
    buffer: Vec<u8>,
    pub(super) bytes_read: u64,
}

impl<'a, F: Fn(&str) + Sync> FileSearcher<'a, F> {
    pub(super) fn new(scan: &'a FileScan<'a, F>) -> Self {
        Self {
            scan,
            // A regex shared between threads makes them wait for its caches.
            matcher: scan.compiled.matcher.clone(),
            buffer: Vec::new(),
            bytes_read: 0,
        }
    }

    /// `remaining` is an upper bound of the matches the result still takes. A
    /// panic becomes an error, because the thread that waits for this file
    /// would otherwise wait forever.
    pub(super) fn search(&mut self, file: &Candidate, remaining: u32) -> FileOutcome {
        catch_unwind(AssertUnwindSafe(|| self.search_file(file, remaining))).unwrap_or_else(|_| {
            Err(WorkspaceSearchError::new(
                WorkspaceSearchErrorKind::Io,
                "Workspace search stopped unexpectedly.",
            ))
        })
    }

    fn search_file(&mut self, file: &Candidate, remaining: u32) -> FileOutcome {
        self.scan.ensure_running()?;
        (self.scan.observe)(&file.relative_path);
        let root = &self.scan.compiled.root;
        let size = match safe_regular_file_metadata(root, &file.path, &file.relative_path) {
            Ok(metadata) if metadata.len() <= MAX_TEXT_FILE_BYTES => metadata.len() as usize,
            _ => return Ok(None),
        };
        let Some(length) = self.read_without_nul(&file.path, size)? else {
            return Ok(None);
        };
        self.scan.ensure_running()?;
        if self.scan.compiled.plain_text
            && matches!(self.matcher.is_match(&self.buffer[..length]), Ok(false))
        {
            return Ok(None);
        }
        let Ok(text) = std::str::from_utf8(&self.buffer[..length]) else {
            return Ok(None);
        };
        self.matches_in_text(&file.relative_path, text, remaining)
    }

    /// Fills the buffer in chunks, so a cancelled search does not wait for the
    /// rest of a large file. `None` when the file cannot be read, holds a NUL
    /// byte or grew over the size limit since its metadata was read.
    fn read_without_nul(
        &mut self,
        path: &Path,
        size: usize,
    ) -> Result<Option<usize>, WorkspaceSearchError> {
        let Ok(mut file) = File::open(path) else {
            return Ok(None);
        };
        self.buffer
            .reserve_exact((size + READ_CHUNK_BYTES).saturating_sub(self.buffer.len()));
        let mut length = 0;
        loop {
            if self.buffer.len() < length + READ_CHUNK_BYTES {
                self.buffer.resize(length + READ_CHUNK_BYTES, 0);
            }
            let read = match file.read(&mut self.buffer[length..length + READ_CHUNK_BYTES]) {
                Ok(0) => return Ok(Some(length)),
                Ok(read) => read,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return Ok(None),
            };
            self.bytes_read += read as u64;
            if self.buffer[length..length + read].contains(&0) {
                return Ok(None);
            }
            length += read;
            if length as u64 > MAX_TEXT_FILE_BYTES {
                return Ok(None);
            }
            self.scan.ensure_running()?;
        }
    }

    fn matches_in_text(&self, relative_path: &str, text: &str, remaining: u32) -> FileOutcome {
        let limit = remaining.min(MAX_MATCHES_PER_FILE) as usize;
        let mut matches = Vec::<WorkspaceSearchMatch>::new();
        let mut has_more_matches = false;
        let mut last_line = 0;
        for (line_index, line) in text.lines().enumerate() {
            self.scan.ensure_running()?;
            let line_number = line_index as u32 + 1;
            last_line = line_number;
            if has_more_matches || matches.len() >= remaining as usize {
                break;
            }
            self.matcher
                .find_iter(line.as_bytes(), |m| {
                    if matches.len() >= limit {
                        has_more_matches = true;
                        return false;
                    }
                    if self.scan.ensure_running().is_err() {
                        return false;
                    }
                    let (start, end) = (m.start(), m.end());
                    let column = line[..start].chars().count() as u32 + 1;
                    let preview = if self.scan.omit_lines {
                        LinePreview::default()
                    } else {
                        clamp_line_context(line, start, end)
                    };
                    matches.push(WorkspaceSearchMatch {
                        id: format!("{relative_path}:{line_number}:{column}:{}", matches.len()),
                        line: line_number,
                        column,
                        match_length: line[start..end].chars().count() as u32,
                        line_content: preview.line_content,
                        display_column: preview.display_column,
                        display_match_length: preview.display_match_length,
                        replacement_preview: None,
                    });
                    true
                })
                .map_err(|error| {
                    WorkspaceSearchError::new(
                        WorkspaceSearchErrorKind::InvalidPattern,
                        error.to_string(),
                    )
                })?;
        }
        self.scan.ensure_running()?;
        let has_later_line = matches.last().is_some_and(|last| last.line < last_line);
        Ok((!matches.is_empty()).then(|| FileMatches {
            relative_path: relative_path.to_string(),
            content_token: content_token(text),
            matches,
            has_more_matches,
            has_later_line,
        }))
    }
}

#[derive(Default)]
pub(super) struct LinePreview {
    pub(super) line_content: String,
    pub(super) display_column: Option<u32>,
    pub(super) display_match_length: Option<u32>,
}

/// Works on byte offsets: a line can be as large as the file, and a copy of
/// its characters for each match would take four times that on every thread.
pub(super) fn clamp_line_context(line: &str, start_byte: usize, end_byte: usize) -> LinePreview {
    let line_len = line.chars().count();
    if line_len <= MAX_LINE_CONTENT_LENGTH {
        return LinePreview {
            line_content: line.to_string(),
            ..LinePreview::default()
        };
    }
    let start = line[..start_byte].chars().count();
    let match_len = line[start_byte..end_byte].chars().count();
    let clamped_match_len = match_len.min(MAX_LINE_CONTENT_LENGTH);
    let left_budget = (MAX_LINE_CONTENT_LENGTH - clamped_match_len) / 2;
    let window_end = (start.saturating_sub(left_budget) + MAX_LINE_CONTENT_LENGTH).min(line_len);
    let window_start = window_end - MAX_LINE_CONTENT_LENGTH;
    let window_start_byte = line[..start_byte]
        .char_indices()
        .rev()
        .take(start - window_start)
        .last()
        .map_or(start_byte, |(byte, _)| byte);
    let window = &line[window_start_byte..];
    let window = window
        .char_indices()
        .nth(MAX_LINE_CONTENT_LENGTH)
        .map_or(window, |(byte, _)| &window[..byte]);
    let mut line_content = String::with_capacity(window.len() + 2 * '…'.len_utf8());
    let mut display_column = (start - window_start) as u32 + 1;
    if window_start > 0 {
        line_content.push('…');
        display_column += 1;
    }
    line_content.push_str(window);
    if window_end < line_len {
        line_content.push('…');
    }
    LinePreview {
        line_content,
        display_column: Some(display_column),
        display_match_length: Some(clamped_match_len as u32),
    }
}
