//! Ending the transport on a failure, and naming the reason.

use std::time::Duration;

use tokio::time::Instant;

use super::JsonLineProcess;
use crate::TransportError;

/// How long a child that closed its stdin gets to finish exiting by itself.
///
/// The kernel closes the pipes of an exiting process before its exit can be
/// seen, normally milliseconds apart. A second also covers a busy computer,
/// and is all that a child which lives on without stdin adds to its error.
const EXIT_AFTER_STDIN_CLOSED: Duration = Duration::from_secs(1);

/// A failure the transport owns until a caller has received it, because a
/// command can cancel the send or receive that is cleaning up after it.
#[derive(Debug)]
pub(super) enum PendingFailure {
    Error(TransportError),
    /// The child closed its stdin. Its exit, if it comes in time, is the reason.
    StdinClosed {
        exit_by: Instant,
    },
    /// The child is gone. Both fields are empty when this transport killed it.
    ProcessEnded {
        code: Option<i32>,
        signal: Option<i32>,
    },
}

impl JsonLineProcess {
    pub(super) async fn fail<T>(&mut self, error: TransportError) -> Result<T, TransportError> {
        self.begin_failure(PendingFailure::Error(error));
        self.kill_child();
        Err(self.finish_failure().await)
    }

    /// Fail because the child no longer reads its stdin.
    pub(super) async fn fail_stdin_closed<T>(&mut self) -> Result<T, TransportError> {
        self.begin_failure(PendingFailure::StdinClosed {
            exit_by: Instant::now() + EXIT_AFTER_STDIN_CLOSED.min(self.shutdown_timeout),
        });
        Err(self.finish_failure().await)
    }

    fn begin_failure(&mut self, failure: PendingFailure) {
        // A cancelled cleanup must never expose the damaged pipe as open.
        self.closed = true;
        self.pending_frame.take();
        self.stdin.take();
        self.pending_error = Some(failure);
    }

    /// Clean up after the pending failure and return it. A caller that is
    /// cancelled leaves it pending, and the next call resumes the same cleanup.
    pub(super) async fn finish_failure(&mut self) -> TransportError {
        // Also settles a closed stdin and reads the rest of stderr, which the
        // error below quotes.
        let _ = self.close_child().await;
        match self.pending_error.take().expect("failure is retained") {
            PendingFailure::Error(error) => error,
            PendingFailure::ProcessEnded { code, signal } => TransportError::ProcessExited {
                code,
                signal,
                stderr: self.stderr_text(),
            },
            PendingFailure::StdinClosed { .. } => unreachable!("settled by close_child"),
        }
    }

    /// Give a child that closed its stdin its time to exit, then kill it with
    /// everything it left running.
    pub(super) async fn settle_closed_stdin(&mut self) {
        let Some(PendingFailure::StdinClosed { exit_by }) = self.pending_error else {
            return;
        };
        let (code, signal) = self.exit_before(exit_by).await;
        // Recorded before the kill, so its status never passes for the child's own.
        self.pending_error = Some(PendingFailure::ProcessEnded { code, signal });
        self.kill_child();
    }

    async fn exit_before(&mut self, deadline: Instant) -> (Option<i32>, Option<i32>) {
        let Some(child) = self.child.as_mut() else {
            return (self.exit_code, self.exit_signal);
        };
        match tokio::time::timeout_at(deadline, child.wait()).await {
            Ok(Ok(status)) => {
                self.record_status(status);
                (self.exit_code, self.exit_signal)
            }
            Ok(Err(_)) | Err(_) => (None, None),
        }
    }
}
