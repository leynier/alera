//! Running a due checkpoint as soon as the writes it waits for have ended.

use super::history_writer::HISTORY_WRITER_QUEUE_CAPACITY;
use super::*;
use crate::terminal_host::session::DURABLE_OUTPUT_BATCH_MAX_BYTES;

#[cfg(test)]
#[path = "history_checkpoint_wait_tests.rs"]
mod history_checkpoint_wait_tests;

impl ServerActor {
    /// A checkpoint is due but accepted output is still being stored. The
    /// writer's next completion runs it. Waiting for the next checkpoint tick
    /// instead finds another write pending for as long as a program prints, so
    /// the stored history would never be trimmed. The tick stays armed as the
    /// fallback.
    pub(super) fn checkpoint_after_history_writes(&mut self, session_id: &str) {
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.wait_for_history_before_checkpoint();
        }
        self.schedule_checkpoint_retry(session_id);
        self.release_pty_ack_if_unblocked(session_id);
    }

    /// Whether new output stays in the session's live batch so that the
    /// accepted writes drain and the waiting checkpoint gets its turn. Closing
    /// and exiting sessions keep writing: they drain history themselves.
    pub(super) fn history_held_for_checkpoint(&self, session_id: &str) -> bool {
        self.checkpoint_can_follow_history(session_id)
            && self
                .history_writers
                .get(session_id)
                .is_some_and(|writer| !writer.failed() && writer.pending_len() > 0)
    }

    /// Runs the waiting checkpoint once no accepted write is in flight.
    pub(super) fn start_waiting_checkpoint(&mut self, session_id: &str) -> bool {
        let writer_pending = self
            .history_writers
            .get(session_id)
            .is_some_and(|writer| writer.pending_len() > 0);
        if writer_pending || !self.checkpoint_can_follow_history(session_id) {
            return false;
        }
        self.spawn_checkpoint_job(session_id);
        // Output that arrived meanwhile is still in the live batch.
        self.schedule_history_retry(session_id);
        true
    }

    /// How much accepted output the session's live batch may hold before its
    /// PTY pauses. While a checkpoint waits or runs, the batch takes the room
    /// the writer's queue has free, so a program keeps printing meanwhile and
    /// no more unstored output is kept than that queue would hold.
    pub(super) fn history_backlog_limit(&self, session_id: &str) -> usize {
        let checkpoint_running = self
            .sessions
            .get(session_id)
            .is_some_and(Session::checkpoint_output_blocked);
        if !checkpoint_running && !self.history_held_for_checkpoint(session_id) {
            return DURABLE_OUTPUT_BATCH_MAX_BYTES;
        }
        let pending = self
            .history_writers
            .get(session_id)
            .map_or(0, |writer| writer.pending_len());
        let free = HISTORY_WRITER_QUEUE_CAPACITY.saturating_sub(pending);
        free.max(1) * DURABLE_OUTPUT_BATCH_MAX_BYTES
    }

    /// Hands the live batch to the writer, which takes one bounded batch at a
    /// time, until nothing is left or the writer's queue is full.
    pub(super) async fn flush_history_backlog(&mut self, session_id: &str) {
        loop {
            let before = self.live_history_len(session_id);
            self.flush_durable_output_batch(session_id).await;
            let after = self.live_history_len(session_id);
            let queue_full = self
                .history_writers
                .get(session_id)
                .is_some_and(|writer| writer.pending_len() >= HISTORY_WRITER_QUEUE_CAPACITY);
            if after == 0 || after >= before || queue_full {
                return;
            }
        }
    }

    fn live_history_len(&self, session_id: &str) -> usize {
        self.sessions
            .get(session_id)
            .map_or(0, Session::durable_output_batch_len)
    }

    fn checkpoint_can_follow_history(&self, session_id: &str) -> bool {
        self.sessions.get(session_id).is_some_and(|session| {
            session.checkpoint_waits_for_history()
                && !session.checkpoint_job_active()
                && session.durable_output_failure_count() == 0
                && !session.history_barrier_held()
                && !session.has_deferred_exit()
        })
    }
}
