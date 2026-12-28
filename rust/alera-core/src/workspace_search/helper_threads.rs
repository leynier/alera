//! Helper threads that read and match files ahead of the searching thread.
//!
//! The searching thread walks the workspace, puts the files on a `ReadAhead`
//! in walk order and takes their results back in that order, so the result is
//! the one a single thread finds.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;

use super::file_matches::{Candidate, FileMatches, FileOutcome, FileScan, FileSearcher};
use super::MAX_MATCHES_PER_FILE;

/// Helper threads of all searches of this process together. Each search also
/// works on the thread that called it.
pub(super) const MAX_HELPER_THREADS: usize = 3;
/// Files between the oldest one without a result and the newest one walked.
pub(super) const READ_AHEAD_FILES: usize = 512;
/// Files a thread takes at once.
pub(super) const MAX_CLAIMED_FILES: usize = 16;

pub(super) struct HelperLimit {
    max: usize,
    running: AtomicUsize,
}

impl HelperLimit {
    pub(super) const fn new(max: usize) -> Self {
        Self {
            max,
            running: AtomicUsize::new(0),
        }
    }

    pub(super) fn shared() -> &'static Self {
        static SHARED: OnceLock<HelperLimit> = OnceLock::new();
        SHARED.get_or_init(|| {
            Self::new(helper_threads_for(
                thread::available_parallelism().map_or(1, |count| count.get()),
            ))
        })
    }

    fn acquire(&self) -> Option<HelperPermit<'_>> {
        self.running
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |running| {
                (running < self.max).then_some(running + 1)
            })
            .ok()
            .map(|_| HelperPermit { limit: self })
    }

    pub(super) fn has_free(&self) -> bool {
        self.running.load(Ordering::Acquire) < self.max
    }

    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.running.load(Ordering::Acquire)
    }
}

/// With its helpers a search uses at most half of the processors, so it has
/// none on a machine with one, two or three.
pub(super) fn helper_threads_for(processors: usize) -> usize {
    (processors / 2).saturating_sub(1).min(MAX_HELPER_THREADS)
}

struct HelperPermit<'a> {
    limit: &'a HelperLimit,
}

impl Drop for HelperPermit<'_> {
    fn drop(&mut self) {
        self.limit.running.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) struct ReadAhead {
    max_results: usize,
    max_threads: usize,
    state: Mutex<State>,
    work_ready: Condvar,
    oldest_ready: Condvar,
}

#[derive(Default)]
struct State {
    /// Walked files without a collected result, oldest first.
    slots: VecDeque<Slot>,
    /// Files collected before `slots[0]`.
    collected: usize,
    /// How many of `slots` are claimed. They are always the oldest.
    claimed: usize,
    /// Matches in the collected files, and in all the files read so far.
    collected_matches: usize,
    found_matches: usize,
    idle_helpers: usize,
    closed: bool,
}

struct Slot {
    entry: u64,
    file: Option<Candidate>,
    outcome: Option<FileOutcome>,
}

/// Files one thread works on, and what it found in them.
#[derive(Default)]
pub(super) struct Claim {
    first: usize,
    remaining: u32,
    files: Vec<Candidate>,
    outcomes: Vec<FileOutcome>,
}

/// A file with matches and the position of its entry in the walk.
pub(super) struct CollectedFile {
    pub(super) entry: u64,
    pub(super) file: FileMatches,
}

impl ReadAhead {
    pub(super) fn new(max_results: u32, collected_matches: u32, limit: &HelperLimit) -> Self {
        Self {
            max_results: max_results as usize,
            max_threads: limit.max + 1,
            state: Mutex::new(State {
                collected_matches: collected_matches as usize,
                found_matches: collected_matches as usize,
                ..State::default()
            }),
            work_ready: Condvar::new(),
            oldest_ready: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether more walked files can be useful now. Files are read in walk
    /// order, so once the files already read fill the result, a later one
    /// cannot be part of it.
    pub(super) fn has_room(&self, files: usize) -> bool {
        let state = self.state();
        state.found_matches < self.max_results && state.slots.len() + files <= READ_AHEAD_FILES
    }

    /// Adds walked files. True when they wait and no helper is free for them.
    pub(super) fn push(&self, files: &mut Vec<Candidate>) -> bool {
        let mut state = self.state();
        state.slots.extend(files.drain(..).map(|file| Slot {
            entry: file.entry,
            file: Some(file),
            outcome: None,
        }));
        let waiting = state.slots.len() > state.claimed;
        if waiting && state.idle_helpers > 0 {
            self.work_ready.notify_all();
            return false;
        }
        waiting
    }

    /// Results of the oldest files, as far as they are complete. Returns the
    /// first file that failed, which has to be searched again: it was read
    /// with a larger limit than the files before it leave, so it can fail
    /// behind the last match the result takes.
    pub(super) fn collect(&self, into: &mut Vec<CollectedFile>) -> Option<Candidate> {
        let mut state = self.state();
        while state
            .slots
            .front()
            .is_some_and(|slot| slot.outcome.is_some())
        {
            let slot = state.slots.pop_front()?;
            state.collected += 1;
            state.claimed -= 1;
            match slot.outcome? {
                Ok(Some(file)) => {
                    state.collected_matches += file.matches.len();
                    into.push(CollectedFile {
                        entry: slot.entry,
                        file,
                    });
                }
                Ok(None) => {}
                Err(_) => return slot.file,
            }
        }
        None
    }

    /// Takes the oldest files nobody works on. A claim is small enough that
    /// the files being read can hold about one full result, not more.
    fn claim_from(&self, state: &mut State, claim: &mut Claim) -> bool {
        if state.closed || state.found_matches >= self.max_results {
            return false;
        }
        let missing = self.max_results - state.found_matches;
        let waiting = state.slots.len() - state.claimed;
        let count = (missing / (MAX_MATCHES_PER_FILE as usize * self.max_threads))
            .min(waiting.div_ceil(self.max_threads))
            .clamp(1, MAX_CLAIMED_FILES)
            .min(waiting);
        if count == 0 {
            return false;
        }
        let first = state.claimed;
        claim.first = state.collected + first;
        claim.remaining = (self.max_results - state.collected_matches) as u32;
        claim.files.clear();
        claim.files.extend(
            state
                .slots
                .range_mut(first..first + count)
                .filter_map(|slot| slot.file.take()),
        );
        state.claimed += count;
        true
    }

    pub(super) fn claim(&self, claim: &mut Claim) -> bool {
        self.claim_from(&mut self.state(), claim)
    }

    /// Waits for files. False once the search has its result.
    fn claim_or_wait(&self, claim: &mut Claim) -> bool {
        let mut state = self.state();
        while !self.claim_from(&mut state, claim) {
            if state.closed {
                return false;
            }
            state.idle_helpers += 1;
            state = self
                .work_ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
            state.idle_helpers -= 1;
        }
        true
    }

    fn finish(&self, claim: &mut Claim) {
        let mut state = self.state();
        let first = claim.first - state.collected;
        let results = claim.files.drain(..).zip(claim.outcomes.drain(..));
        for (index, (file, outcome)) in results.enumerate() {
            let slot = &mut state.slots[first + index];
            let mut matches = 0;
            match &outcome {
                Ok(found) => matches = found.as_ref().map_or(0, |found| found.matches.len()),
                Err(_) => slot.file = Some(file),
            }
            slot.outcome = Some(outcome);
            state.found_matches += matches;
        }
        if first == 0 {
            self.oldest_ready.notify_one();
        }
    }

    /// Waits until the oldest file has a result. False when no file is left.
    pub(super) fn wait_for_oldest(&self) -> bool {
        let mut state = self.state();
        while let Some(oldest) = state.slots.front() {
            if oldest.outcome.is_some() {
                return true;
            }
            state = self
                .oldest_ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        false
    }

    /// Reads the claimed files.
    pub(super) fn work<F: Fn(&str) + Sync>(
        &self,
        claim: &mut Claim,
        searcher: &mut FileSearcher<'_, F>,
    ) {
        for file in &claim.files {
            claim.outcomes.push(searcher.search(file, claim.remaining));
        }
        self.finish(claim);
    }

    fn close(&self) {
        self.state().closed = true;
        self.work_ready.notify_all();
    }
}

/// Ends the helpers when the searching thread leaves, whatever the reason.
/// The thread scope waits for them, so without it a panic would hang.
pub(super) struct EndOnDrop<'a> {
    pub(super) read_ahead: &'a ReadAhead,
    pub(super) ended: &'a AtomicBool,
}

impl Drop for EndOnDrop<'_> {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Relaxed);
        self.read_ahead.close();
    }
}

/// Starts one more helper, unless the searches of this process already use
/// all of them or the system gives no thread.
pub(super) fn spawn_helper<'scope, 'env, F: Fn(&str) + Sync>(
    scope: &'scope thread::Scope<'scope, 'env>,
    limit: &'env HelperLimit,
    read_ahead: &'env ReadAhead,
    scan: &'env FileScan<'env, F>,
) -> bool {
    let Some(permit) = limit.acquire() else {
        return false;
    };
    thread::Builder::new()
        .name("workspace-search".to_string())
        .spawn_scoped(scope, move || {
            let _permit = permit;
            let mut searcher = FileSearcher::new(scan);
            let mut claim = Claim::default();
            while read_ahead.claim_or_wait(&mut claim) {
                read_ahead.work(&mut claim, &mut searcher);
            }
        })
        .is_ok()
}
