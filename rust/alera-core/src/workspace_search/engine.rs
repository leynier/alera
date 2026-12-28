use std::iter::Fuse;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use ignore::{Walk, WalkBuilder};

use super::compile::CompiledSearch;
use super::file_matches::{Candidate, FileMatches, FileScan, FileSearcher};
use super::globs::matches_globs;
use super::helper_threads::{
    spawn_helper, Claim, CollectedFile, EndOnDrop, HelperLimit, ReadAhead, MAX_CLAIMED_FILES,
};
use super::paths::{is_protected_relative_path, relative_string, should_walk_entry};
use super::{
    WorkspaceSearchError, WorkspaceSearchErrorKind, WorkspaceSearchFileResult,
    WorkspaceSearchResult,
};

/// Work one thread does before helpers may start, and that must be left for
/// them. Starting them costs more than they save in a small folder, or when a
/// common word has almost filled the result.
pub(super) const FILES_BEFORE_HELPERS: usize = 32;
const BYTES_BEFORE_HELPERS: u64 = 1024 * 1024;
/// Entries walked before the files found among them are handed out.
const ENTRIES_PER_STEP: usize = 64;

pub(super) fn run_search(
    compiled: &CompiledSearch,
    omit_lines: bool,
    cancellation: Option<&AtomicBool>,
) -> Result<WorkspaceSearchResult, WorkspaceSearchError> {
    run_search_with(
        compiled,
        omit_lines,
        cancellation,
        HelperLimit::shared(),
        |_| {},
    )
}

pub(super) fn run_search_with(
    compiled: &CompiledSearch,
    omit_lines: bool,
    cancellation: Option<&AtomicBool>,
    limit: &HelperLimit,
    observe: impl Fn(&str) + Sync,
) -> Result<WorkspaceSearchResult, WorkspaceSearchError> {
    let ended = AtomicBool::new(false);
    let scan = FileScan {
        compiled,
        omit_lines,
        cancellation,
        ended: &ended,
        observe: &observe,
    };
    let mut walk = CandidateWalk::new(compiled);
    let mut found = FoundMatches::new(compiled.max_results);
    let mut searcher = FileSearcher::new(&scan);
    let mut files = 0;
    while let Some(entry) = walk.next() {
        ensure_not_cancelled(cancellation)?;
        if found.remaining() == 0 {
            found.result.truncated = true;
            break;
        }
        let Some(file) = entry else {
            continue;
        };
        if let Some(matches) = searcher.search(&file, found.remaining())? {
            found.add(matches);
        }
        files += 1;
        if (found.leaves_work(files, FILES_BEFORE_HELPERS as u64)
            || found.leaves_work(searcher.bytes_read, BYTES_BEFORE_HELPERS))
            && limit.has_free()
        {
            search_with_helpers(&scan, limit, &mut walk, &mut found, &mut searcher)?;
            break;
        }
    }
    Ok(found.result)
}

/// Finishes the walk with helper threads. They are gone when this returns.
fn search_with_helpers<F: Fn(&str) + Sync>(
    scan: &FileScan<'_, F>,
    limit: &HelperLimit,
    walk: &mut CandidateWalk<'_>,
    found: &mut FoundMatches,
    searcher: &mut FileSearcher<'_, F>,
) -> Result<(), WorkspaceSearchError> {
    let read_ahead = ReadAhead::new(scan.compiled.max_results, found.result.total_matches, limit);
    thread::scope(|scope| {
        let _end = EndOnDrop {
            read_ahead: &read_ahead,
            ended: scan.ended,
        };
        let mut claim = Claim::default();
        let mut walked = Vec::with_capacity(MAX_CLAIMED_FILES);
        let mut collected = Vec::new();
        let mut walking = true;
        loop {
            ensure_not_cancelled(scan.cancellation)?;
            let failed = read_ahead.collect(&mut collected);
            for file in collected.drain(..) {
                found.add(file.file);
                if found.remaining() == 0 {
                    scan.ended.store(true, Ordering::Relaxed);
                    found.result.truncated =
                        found.result.truncated || walk.has_entry_after(file.entry);
                    return Ok(());
                }
            }
            if let Some(file) = failed {
                if let Some(matches) = searcher.search(&file, found.remaining())? {
                    collected.push(CollectedFile {
                        entry: file.entry,
                        file: matches,
                    });
                }
                continue;
            }
            if walking && read_ahead.has_room(MAX_CLAIMED_FILES) {
                walking = walk.step(&mut walked, scan.cancellation)?;
                if read_ahead.push(&mut walked) {
                    spawn_helper(scope, limit, &read_ahead, scan);
                }
            } else if read_ahead.claim(&mut claim) {
                read_ahead.work(&mut claim, searcher);
            } else if !read_ahead.wait_for_oldest() {
                return Ok(());
            }
        }
    })
}

/// The files a search may read, in the order of the directory entries.
struct CandidateWalk<'a> {
    compiled: &'a CompiledSearch,
    entries: Fuse<Walk>,
    walked: u64,
}

impl<'a> CandidateWalk<'a> {
    fn new(compiled: &'a CompiledSearch) -> Self {
        let mut walker = WalkBuilder::new(&compiled.root);
        let root = compiled.root.clone();
        walker
            .hidden(false)
            .git_ignore(true)
            .git_exclude(true)
            .parents(true)
            .filter_entry(move |entry| should_walk_entry(&root, entry.path()));
        if compiled.include_ignored {
            walker
                .ignore(false)
                .git_global(false)
                .git_ignore(false)
                .git_exclude(false);
        }
        Self {
            compiled,
            entries: walker.build().fuse(),
            walked: 0,
        }
    }

    /// The next entry, which is `Some(None)` when it is not a file to search.
    fn next(&mut self) -> Option<Option<Candidate>> {
        let entry = self.entries.next()?;
        self.walked += 1;
        Some(entry.ok().and_then(|entry| self.candidate(entry)))
    }

    fn candidate(&self, entry: ignore::DirEntry) -> Option<Candidate> {
        // The type of a link is not a file, because links are not followed.
        if !entry.file_type()?.is_file() {
            return None;
        }
        let root = &self.compiled.root;
        let relative_path = relative_string(root, entry.path())?;
        if is_protected_relative_path(&relative_path)
            || !matches_globs(&relative_path, &self.compiled.include, true)
            || matches_globs(&relative_path, &self.compiled.exclude, false)
        {
            return None;
        }
        Some(Candidate {
            path: entry.into_path(),
            relative_path,
            entry: self.walked,
        })
    }

    /// Walks a few entries. False at the end of the workspace.
    fn step(
        &mut self,
        files: &mut Vec<Candidate>,
        cancellation: Option<&AtomicBool>,
    ) -> Result<bool, WorkspaceSearchError> {
        for _ in 0..ENTRIES_PER_STEP {
            ensure_not_cancelled(cancellation)?;
            match self.next() {
                Some(Some(file)) => files.push(file),
                Some(None) => {}
                None => return Ok(false),
            }
            if files.len() == MAX_CLAIMED_FILES {
                break;
            }
        }
        Ok(true)
    }

    fn has_entry_after(&mut self, entry: u64) -> bool {
        self.walked > entry || self.entries.next().is_some()
    }
}

struct FoundMatches {
    max_results: u32,
    result: WorkspaceSearchResult,
}

impl FoundMatches {
    fn new(max_results: u32) -> Self {
        Self {
            max_results,
            result: WorkspaceSearchResult {
                files: Vec::new(),
                total_matches: 0,
                truncated: false,
            },
        }
    }

    fn remaining(&self) -> u32 {
        self.max_results - self.result.total_matches
    }

    /// Whether `done` reached `least` and, at the rate of matches so far, as
    /// much is left before the result is full.
    fn leaves_work(&self, done: u64, least: u64) -> bool {
        done >= least
            && u64::from(self.remaining()) * done >= least * u64::from(self.result.total_matches)
            && self.remaining() > 0
    }

    /// Adds the next file in walk order. It was read without knowing how many
    /// matches the files before it have, so it can hold too many.
    fn add(&mut self, mut file: FileMatches) {
        let remaining = self.remaining() as usize;
        self.result.truncated |= file.has_more_matches
            || file.matches.len() > remaining
            || (file.matches.len() == remaining && file.has_later_line);
        file.matches.truncate(remaining);
        self.result.total_matches += file.matches.len() as u32;
        self.result.files.push(WorkspaceSearchFileResult {
            relative_path: file.relative_path,
            content_token: file.content_token,
            matches: file.matches,
        });
    }
}

pub(super) fn ensure_not_cancelled(
    cancellation: Option<&AtomicBool>,
) -> Result<(), WorkspaceSearchError> {
    if cancellation.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(WorkspaceSearchError::new(
            WorkspaceSearchErrorKind::Cancelled,
            "search cancelled",
        ));
    }
    Ok(())
}
