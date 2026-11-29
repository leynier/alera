//! The step a provider is on while it starts a session or a turn, reported
//! only from protocol signals (an awaited request or a notification with one
//! meaning), never from a timer.

use std::sync::{Arc, Mutex};

/// The provider is opening its first API request or connection.
pub const STARTUP_PHASE_CONNECTING: &str = "connecting";
/// The provider is checking or refreshing its sign-in.
pub const STARTUP_PHASE_AUTH: &str = "auth";
/// The provider is starting the MCP servers the session needs.
pub const STARTUP_PHASE_MCP: &str = "mcp";
/// The provider is loading an earlier native session.
pub const STARTUP_PHASE_RESUME: &str = "resume";

/// Longest phase a reporter passes on; clients show a generic label for any
/// phase they do not know.
pub const STARTUP_PHASE_MAX_LEN: usize = 64;

type Sink = dyn Fn(Option<&str>) + Send + Sync;

/// Where a provider reports its startup phase. The default reporter drops
/// every report. Repeating the current phase reports nothing.
#[derive(Clone, Default)]
pub struct StartupPhaseReporter {
    sink: Option<Arc<Sink>>,
    current: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for StartupPhaseReporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StartupPhaseReporter")
            .field("current", &self.current())
            .finish()
    }
}

impl StartupPhaseReporter {
    pub fn new(sink: impl Fn(Option<&str>) + Send + Sync + 'static) -> Self {
        Self {
            sink: Some(Arc::new(sink)),
            current: Arc::default(),
        }
    }

    /// Reports `phase`, or that startup no longer waits on any step.
    pub fn report(&self, phase: Option<&str>) {
        let phase = phase
            .map(str::trim)
            .filter(|phase| !phase.is_empty() && phase.len() <= STARTUP_PHASE_MAX_LEN);
        let Ok(mut current) = self.current.lock() else {
            return;
        };
        if current.as_deref() == phase {
            return;
        }
        *current = phase.map(ToOwned::to_owned);
        if let Some(sink) = &self.sink {
            sink(phase);
        }
    }

    pub fn clear(&self) {
        self.report(None);
    }

    pub fn current(&self) -> Option<String> {
        self.current.lock().ok().and_then(|current| current.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_and_invalid_phases_report_nothing_new() {
        let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
        let sink = seen.clone();
        let reporter = StartupPhaseReporter::new(move |phase| {
            sink.lock().unwrap().push(phase.map(ToOwned::to_owned));
        });
        reporter.report(Some(STARTUP_PHASE_MCP));
        reporter.report(Some(STARTUP_PHASE_MCP));
        reporter.clone().report(Some(" "));
        reporter.clear();
        reporter.clear();
        assert_eq!(
            *seen.lock().unwrap(),
            vec![Some("mcp".to_owned()), None],
            "a clone shares the current phase and a blank phase clears it"
        );
    }

    #[test]
    fn default_reporter_keeps_the_phase_without_a_sink() {
        let reporter = StartupPhaseReporter::default();
        reporter.report(Some(STARTUP_PHASE_RESUME));
        assert_eq!(reporter.current().as_deref(), Some("resume"));
    }
}
