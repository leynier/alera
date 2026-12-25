//! A host exit that waits for the response announcing it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::terminal_host::server::ServerCommand;
use crate::terminal_host::ServerInbox;

/// How long a connected client may take to read the response before the host
/// exits anyway.
pub(crate) const EXIT_RESPONSE_GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostExitKind {
    Restart,
    Shutdown,
}

/// An exit the host already accepted. It travels behind the response on the
/// client's lane, so disposing the actor cannot drop that response.
///
/// The caller usually hangs up as soon as it has read the response, and the
/// connection loop may see that end of stream before it reaches this marker.
/// Losing the connection therefore releases the exit instead of cancelling it:
/// whatever drops the last owner (a closed lane, an ended loop, a rejected
/// send) requests it.
#[derive(Debug)]
pub struct HostExitRequest {
    inbox: ServerInbox,
    kind: HostExitKind,
    requires_receipt: bool,
    requested: AtomicBool,
}

impl HostExitRequest {
    /// Exits once the response is written, the connection is gone, or
    /// [`EXIT_RESPONSE_GRACE`] has passed, whichever comes first.
    pub fn after_response(inbox: ServerInbox, kind: HostExitKind) -> Arc<Self> {
        let request = Self::new(inbox, kind, false);
        let pending = Arc::downgrade(&request);
        tokio::spawn(async move {
            tokio::time::sleep(EXIT_RESPONSE_GRACE).await;
            if let Some(request) = pending.upgrade() {
                request.request();
            }
        });
        request
    }

    /// Exits only once the response is written. A relay peer that is cancelled
    /// or expires before its write receipt never restarts the host.
    pub fn after_receipt(inbox: ServerInbox, kind: HostExitKind) -> Arc<Self> {
        Self::new(inbox, kind, true)
    }

    fn new(inbox: ServerInbox, kind: HostExitKind, requires_receipt: bool) -> Arc<Self> {
        Arc::new(Self {
            inbox,
            kind,
            requires_receipt,
            requested: AtomicBool::new(false),
        })
    }

    pub fn request(&self) {
        if self.requested.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.inbox.send(match self.kind {
            HostExitKind::Restart => ServerCommand::RequestedRestart,
            HostExitKind::Shutdown => ServerCommand::RequestedShutdown,
        });
    }
}

impl Drop for HostExitRequest {
    fn drop(&mut self) {
        if !self.requires_receipt {
            self.request();
        }
    }
}

#[cfg(test)]
#[path = "client_exit_request_tests.rs"]
mod tests;
