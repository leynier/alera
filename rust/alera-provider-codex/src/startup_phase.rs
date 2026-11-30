//! The startup step Codex is on, from its own signals: `thread/resume` while
//! it loads an earlier thread, and `mcpServer/startupStatus/updated` while
//! the session thread's MCP servers start. Once the thread's turn opens
//! Codex may answer without its servers, so the MCP step ends there.

use alera_provider_protocol::{StartupPhaseReporter, STARTUP_PHASE_MCP, STARTUP_PHASE_RESUME};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) struct StartupPhases {
    reporter: StartupPhaseReporter,
    resuming: bool,
    starting_mcp: BTreeSet<String>,
    turn_open: bool,
}

impl StartupPhases {
    pub(crate) fn set_reporter(&mut self, reporter: StartupPhaseReporter) {
        self.reporter = reporter;
        self.report();
    }

    pub(crate) fn resuming(&mut self, resuming: bool) {
        self.resuming = resuming;
        self.report();
    }

    /// A notification about the session's own thread (not a child's).
    pub(crate) fn observe(&mut self, method: &str, params: &Value) {
        match method {
            "mcpServer/startupStatus/updated" => {
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return;
                };
                let starting = params.get("status").and_then(Value::as_str) == Some("starting");
                if starting && !self.turn_open {
                    self.starting_mcp.insert(name.to_owned());
                } else {
                    self.starting_mcp.remove(name);
                }
            }
            "turn/started" => {
                self.turn_open = true;
                self.starting_mcp.clear();
            }
            "turn/completed" | "turn/aborted" => self.turn_open = false,
            _ => return,
        }
        self.report();
    }

    fn report(&self) {
        let phase = if self.resuming {
            Some(STARTUP_PHASE_RESUME)
        } else if !self.starting_mcp.is_empty() {
            Some(STARTUP_PHASE_MCP)
        } else {
            None
        };
        self.reporter.report(phase);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    fn recording() -> (StartupPhases, Arc<Mutex<Vec<Option<String>>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        let mut phases = StartupPhases::default();
        phases.set_reporter(StartupPhaseReporter::new(move |phase| {
            sink.lock().unwrap().push(phase.map(ToOwned::to_owned));
        }));
        (phases, seen)
    }

    fn status(name: &str, status: &str) -> Value {
        json!({ "threadId": "t", "name": name, "status": status })
    }

    #[test]
    fn mcp_step_lasts_until_every_server_settles() {
        let (mut phases, seen) = recording();
        phases.observe("mcpServer/startupStatus/updated", &status("a", "starting"));
        phases.observe("mcpServer/startupStatus/updated", &status("b", "starting"));
        phases.observe("mcpServer/startupStatus/updated", &status("a", "ready"));
        phases.observe("mcpServer/startupStatus/updated", &status("b", "failed"));
        assert_eq!(*seen.lock().unwrap(), vec![Some("mcp".into()), None]);
    }

    #[test]
    fn an_open_turn_ends_the_mcp_step() {
        let (mut phases, seen) = recording();
        phases.observe("mcpServer/startupStatus/updated", &status("a", "starting"));
        phases.observe("turn/started", &json!({}));
        phases.observe("mcpServer/startupStatus/updated", &status("b", "starting"));
        assert_eq!(*seen.lock().unwrap(), vec![Some("mcp".into()), None]);
    }

    #[test]
    fn resume_wins_over_mcp() {
        let (mut phases, seen) = recording();
        phases.resuming(true);
        phases.observe("mcpServer/startupStatus/updated", &status("a", "starting"));
        phases.resuming(false);
        phases.observe("mcpServer/startupStatus/updated", &status("a", "ready"));
        assert_eq!(
            *seen.lock().unwrap(),
            vec![Some("resume".into()), Some("mcp".into()), None]
        );
    }
}
