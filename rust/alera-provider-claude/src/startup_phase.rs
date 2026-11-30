//! The startup step Claude Code is on, from its own signals: loading the
//! session it resumes while the CLI boots, and its process's first API
//! request (`system/status` with `requesting`) until anything else arrives.
//! Later requests are the model at work, so they report nothing.

use alera_provider_protocol::{
    StartupPhaseReporter, STARTUP_PHASE_CONNECTING, STARTUP_PHASE_RESUME,
};
use claude_agent_sdk::Message;
use serde_json::Value;

#[derive(Default)]
pub(crate) struct ClaudeStartupPhase {
    reporter: StartupPhaseReporter,
    requested: bool,
    connecting: bool,
}

impl ClaudeStartupPhase {
    pub(crate) fn set_reporter(&mut self, reporter: StartupPhaseReporter) {
        self.reporter = reporter;
    }

    pub(crate) fn resuming(&mut self, resuming: bool) {
        self.reporter
            .report(resuming.then_some(STARTUP_PHASE_RESUME));
    }

    pub(crate) fn observe(&mut self, message: &Message) {
        match message {
            Message::System(system) if system.subtype.eq_ignore_ascii_case("status") => {
                let status = system
                    .data
                    .get("status")
                    .or_else(|| system.raw.get("status"))
                    .and_then(Value::as_str);
                if status == Some("requesting") && !self.requested {
                    self.requested = true;
                    self.connecting = true;
                    self.reporter.report(Some(STARTUP_PHASE_CONNECTING));
                }
            }
            // Background tasks of earlier turns stream while the request hangs.
            Message::System(system) if system.subtype.starts_with("task_") => {}
            Message::StreamEvent(event) if event.parent_tool_use_id.is_some() => {}
            Message::Assistant(assistant) if assistant.parent_tool_use_id.is_some() => {}
            Message::User(user) if user.parent_tool_use_id.is_some() => {}
            _ => self.answered(),
        }
    }

    /// The turn ended or the process stopped, so nothing waits on startup.
    pub(crate) fn answered(&mut self) {
        if std::mem::take(&mut self.connecting) {
            self.reporter.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    #[test]
    fn only_the_first_request_of_the_process_is_connecting() {
        let seen = Arc::new(Mutex::new(Vec::<Option<String>>::new()));
        let sink = seen.clone();
        let mut phase = ClaudeStartupPhase::default();
        phase.set_reporter(StartupPhaseReporter::new(move |value| {
            sink.lock().unwrap().push(value.map(ToOwned::to_owned));
        }));
        let requesting = Message::from_value(
            json!({"type": "system", "subtype": "status", "status": "requesting"}),
        );
        let task = Message::from_value(json!({"type": "system", "subtype": "task_progress"}));
        let answer = Message::from_value(json!({
            "type": "stream_event", "uuid": "u", "session_id": "s", "event": {}
        }));
        phase.observe(&requesting);
        phase.observe(&task);
        phase.observe(&answer);
        phase.observe(&requesting);
        phase.observe(&answer);
        assert_eq!(*seen.lock().unwrap(), vec![Some("connecting".into()), None]);
    }
}
