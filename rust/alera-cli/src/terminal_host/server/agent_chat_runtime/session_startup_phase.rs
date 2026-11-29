//! The step a provider reports while a session or turn starts. The provider
//! reports through a `StartupPhaseReporter` the runtime hands it before it
//! initializes; the actor watches that channel and mirrors the latest phase
//! into `session.startupPhase`. Clients show it until the turn's first output.

use alera_provider_protocol::StartupPhaseReporter;
use tokio::sync::watch;

use super::session::ChatSession;

impl ChatSession {
    /// A reporter for the provider about to start. Reports from any earlier
    /// provider's reporter are no longer read.
    pub(super) fn startup_phase_reporter(&mut self) -> StartupPhaseReporter {
        let (tx, rx) = watch::channel(None::<String>);
        self.startup_phase = Some(rx);
        self.set_startup_phase(None);
        StartupPhaseReporter::new(move |phase| {
            tx.send_replace(phase.map(ToOwned::to_owned));
        })
    }

    /// `reporting` is false once the reporter is gone with its provider.
    pub(super) async fn startup_phase_changed(&mut self, reporting: bool) {
        let phase = if reporting {
            self.startup_phase
                .as_mut()
                .and_then(|rx| rx.borrow_and_update().clone())
        } else {
            self.startup_phase = None;
            None
        };
        if self.set_startup_phase(phase) {
            let _ = self.flush().await;
        }
    }

    /// Stops reading the provider's reports and clears the phase, for a
    /// provider that stopped or failed. The caller flushes.
    pub(super) fn end_startup_phase(&mut self) {
        self.startup_phase = None;
        self.set_startup_phase(None);
    }

    /// Clears a phase the provider left behind once the turn it started
    /// ended; the next report sets it again.
    pub(super) fn clear_startup_phase(&mut self) {
        self.set_startup_phase(None);
    }

    fn set_startup_phase(&mut self, phase: Option<String>) -> bool {
        if self.header.session.startup_phase == phase {
            return false;
        }
        self.header.session.startup_phase = phase;
        true
    }
}

#[cfg(test)]
#[path = "session_startup_phase_tests.rs"]
mod tests;
