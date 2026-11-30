//! Turns stuck in provider retries, as T3 Code 66a40c7ca8 and 00766e2c02:
//! Codex waits for the network without limit and a hung Claude request can
//! take minutes per attempt, so a turn that keeps retrying for
//! [StopTiming::retry_budget] without other progress is stopped and ends
//! failed instead of running forever.
//!
//! [StopTiming::retry_budget]: super::session_stop::StopTiming::retry_budget

use alera_provider_protocol::{EventKind, ProviderEvent};
use tokio::time::Instant;

use super::session::ChatSession;

/// The failure a turn the watchdog stopped records.
pub(crate) const RETRY_STALLED_MESSAGE: &str =
    "The provider kept retrying for 10 minutes without recovering, so the turn was stopped.";
pub(crate) const RETRY_STALLED_REASON: &str = "providerRetryStalled";

/// The running turn's retry window.
#[derive(Debug)]
pub(crate) struct RetryWatch {
    turn_id: String,
    deadline: Instant,
    /// The watchdog sent the Stop; the turn's interrupted end is a failure.
    stalled: bool,
}

impl ChatSession {
    /// Opens the window on the first retry of the running turn and closes it
    /// on any other progress.
    pub(super) fn observe_retry(&mut self, event: &ProviderEvent) {
        if self.retry_watch.as_ref().is_some_and(|watch| watch.stalled) {
            return;
        }
        let progress = matches!(
            event.kind,
            EventKind::ContentDelta
                | EventKind::ItemStarted
                | EventKind::ItemUpdated
                | EventKind::ItemCompleted
        );
        match event.provider_retry() {
            Some(true) => {
                let Some(turn_id) = self.header.session.active_turn_id.clone() else {
                    return;
                };
                if self
                    .retry_watch
                    .as_ref()
                    .is_some_and(|watch| watch.turn_id == turn_id)
                {
                    return;
                }
                self.retry_watch = Some(RetryWatch {
                    turn_id,
                    deadline: Instant::now() + self.deps.stop_timing.retry_budget,
                    stalled: false,
                });
            }
            Some(false) => self.retry_watch = None,
            None if progress => self.retry_watch = None,
            None => {}
        }
    }

    /// When the open retry window runs out, if one is open.
    pub(super) fn retry_deadline(&self) -> Option<Instant> {
        self.retry_watch
            .as_ref()
            .filter(|watch| !watch.stalled)
            .map(|watch| watch.deadline)
    }

    /// The window ran out with the turn still retrying: stop it.
    pub(super) async fn retry_deadline_passed(&mut self) {
        let active = self.header.session.active_turn_id.clone();
        let Some(watch) = self.retry_watch.as_mut() else {
            return;
        };
        if active.as_deref() != Some(watch.turn_id.as_str()) {
            self.retry_watch = None;
            return;
        }
        watch.stalled = true;
        let turn_id = watch.turn_id.clone();
        tracing::warn!(chat_id = %self.header.chat_id, turn_id = %turn_id, "stopping a turn stuck in provider retries");
        if let Err(error) = self.interrupt(Some(&turn_id)).await {
            tracing::warn!(chat_id = %self.header.chat_id, error = %error, "the stuck turn could not be stopped");
        }
    }

    /// Closes the window of an ending turn. A turn the watchdog stopped
    /// ends failed with its message instead of interrupted.
    pub(super) fn retry_stall_end(&mut self, turn_id: &str, status: &str) -> bool {
        let stalled = self
            .retry_watch
            .take()
            .is_some_and(|watch| watch.stalled && watch.turn_id == turn_id);
        stalled && matches!(status, "interrupted" | "cancelled")
    }
}
