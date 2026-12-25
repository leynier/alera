//! What a satellite last said about the owner of a remote automation run.
//!
//! Reconciliation runs on the actor, so it must not wait on a host link: it
//! reads the answer cached here, asks again on a spawned task when the link is
//! attached, and treats a host without a link as unreachable for this tick
//! while the supervisor connects it. The answer comes back as
//! [`ServerCommand::AutomationRemoteOwnerStatus`], and a changed answer runs
//! reconciliation again so it does not wait for the next tick.

use std::time::Duration;

use alera_core::runtime::AutomationRun;
use serde_json::{json, Value};

use super::{ServerActor, ServerCommand};

/// How long a satellite gets to answer one owner question.
const OWNER_STATUS_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Default)]
pub(super) struct RemoteOwnerState {
    host_id: String,
    /// The attempt's session. A retry keeps the run id and starts another
    /// session, which the answer about the old one says nothing about.
    session_id: Option<String>,
    state: Option<String>,
    asking: bool,
}

impl RemoteOwnerState {
    /// Forgets the answer, and any question in flight, when they are about
    /// another host or session.
    fn follow(&mut self, host_id: &str, session_id: Option<&str>) {
        if !self.is_about(host_id, session_id) {
            *self = Self {
                host_id: host_id.to_string(),
                session_id: session_id.map(str::to_string),
                ..Self::default()
            };
        }
    }

    fn is_about(&self, host_id: &str, session_id: Option<&str>) -> bool {
        self.host_id == host_id && self.session_id.as_deref() == session_id
    }
}

impl ServerActor {
    /// The cached owner state of `run` on `host`, refreshed in the
    /// background. `None` until a satellite has answered over a live link.
    pub(super) fn remote_owner_state(&mut self, run: &AutomationRun, host: &str) -> Option<String> {
        let Some(link) = self.host_links.attached_link(host) else {
            self.automation_remote_owner_states.remove(&run.id);
            self.host_links.request_connect(host);
            return None;
        };
        let entry = self
            .automation_remote_owner_states
            .entry(run.id.clone())
            .or_default();
        entry.follow(host, run.session_id.as_deref());
        let cached = entry.state.clone();
        if entry.asking {
            return cached;
        }
        entry.asking = true;
        let owner = json!({"sessionId": run.session_id, "workspaceId": run.workspace_id, "tabId": run.tab_id});
        let inbox = self.inbox.clone();
        let run_id = run.id.clone();
        let host_id = host.to_string();
        let session_id = run.session_id.clone();
        tokio::spawn(async move {
            let state = link
                .request_with_timeout("automation.ownerStatus", owner, OWNER_STATUS_TIMEOUT)
                .await
                .ok()
                .and_then(|value| {
                    value
                        .get("state")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                });
            let _ = inbox.send(ServerCommand::AutomationRemoteOwnerStatus {
                run_id,
                host_id,
                session_id,
                state,
            });
        });
        cached
    }

    /// Asks the satellite to end a run's terminal. Fire and forget: the next
    /// owner answer is what proves the terminal closed.
    pub(super) fn terminate_remote_owner(&self, host: &str, session_id: Option<&str>) {
        let Some(link) = self.host_links.attached_link(host) else {
            self.host_links.request_connect(host);
            return;
        };
        let payload = json!({"sessionId": session_id});
        tokio::spawn(async move {
            let _ = link
                .request_with_timeout("terminate", payload, OWNER_STATUS_TIMEOUT)
                .await;
        });
    }

    pub(super) async fn finish_automation_remote_owner_status(
        &mut self,
        run_id: String,
        host_id: String,
        session_id: Option<String>,
        state: Option<String>,
    ) {
        let Some(entry) = self.automation_remote_owner_states.get_mut(&run_id) else {
            return;
        };
        if !entry.is_about(&host_id, session_id.as_deref()) {
            return;
        }
        entry.asking = false;
        if entry.state == state {
            return;
        }
        entry.state = state;
        self.reconcile_automation_runs().await;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::super::actor_test_harness::test_actor;
    use super::*;

    #[test]
    fn a_new_attempt_forgets_what_was_said_about_the_last_one() {
        let mut entry = RemoteOwnerState::default();
        entry.follow("lab", Some("attempt-1"));
        entry.state = Some("exited".into());
        entry.follow("lab", Some("attempt-1"));
        assert_eq!(entry.state.as_deref(), Some("exited"));

        entry.asking = true;
        entry.follow("lab", Some("attempt-2"));
        assert_eq!(entry.state, None);
        assert!(!entry.asking, "the new session is asked about at once");

        entry.state = Some("running".into());
        entry.follow("other", Some("attempt-2"));
        assert_eq!(entry.state, None);
    }

    #[tokio::test]
    async fn a_late_answer_about_the_last_attempt_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        let mut actor = test_actor(&root, HashMap::new(), HashMap::new()).await;
        let mut entry = RemoteOwnerState::default();
        entry.follow("lab", Some("attempt-2"));
        actor
            .automation_remote_owner_states
            .insert("run".into(), entry);

        actor
            .finish_automation_remote_owner_status(
                "run".into(),
                "lab".into(),
                Some("attempt-1".into()),
                Some("exited".into()),
            )
            .await;
        assert_eq!(actor.automation_remote_owner_states["run"].state, None);
    }
}
