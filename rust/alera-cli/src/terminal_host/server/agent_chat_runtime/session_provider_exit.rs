//! A provider session that ends on its own, outside a stop the runtime asked
//! for.

use alera_provider_protocol::ProviderEvent;

use super::session::{ChatSession, CLOSE_TIMEOUT};

impl ChatSession {
    /// A provider that reports an orderly exit with nothing in flight ends
    /// the session as stopped and resumable, the way an idle stop does. An
    /// exit it calls an error, or one during a turn, an open request,
    /// background work or a goal continuation, is a failure.
    pub(super) async fn provider_session_exited(&mut self, event: &ProviderEvent) {
        let orderly = matches!(
            event.payload["exitKind"].as_str(),
            Some("orderly" | "graceful")
        );
        let busy = self.header.session.active_turn_id.is_some()
            || self.deferred_turn.is_some()
            || self.has_live_requests()
            || !self.awaited_tasks.is_empty()
            || self.goal_continuing;
        if !orderly || busy {
            self.provider_failed("The provider session exited.".into())
                .await;
            return;
        }
        let Some(mut provider) = self.provider.take() else {
            return;
        };
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, provider.close()).await;
        self.revoke_launch_credentials("providerExited").await;
        self.end_subagents_of_process("stopped").await;
        self.live_caps = None;
        self.events_armed = false;
        self.end_startup_phase();
        self.set_status("stopped");
        let recovery = self.stopped_recovery("The provider exited while the chat was idle.");
        self.set_recovery(recovery);
        let _ = self.flush().await;
    }
}

impl ChatSession {
    /// Replaces a process whose provider said, as its turn ended, that it
    /// keeps failing until replaced (a lost session, a silent prompt; T3
    /// Code `28bfae00d4`, `3f905cac2e`). The chat stays resumable: the next
    /// turn starts a new process that resumes the native session, or a fresh
    /// one with the chat's history when it cannot.
    pub(super) async fn replace_provider_process(&mut self) {
        let Some(mut provider) = self.provider.take() else {
            return;
        };
        let lost = self.lost_work_of_process().await;
        self.end_subagents_of_process("failed").await;
        self.awaited_tasks.clear();
        self.note_lost_work(&lost);
        let _ = tokio::time::timeout(CLOSE_TIMEOUT, provider.close()).await;
        self.revoke_launch_credentials("providerRestart").await;
        self.live_caps = None;
        self.events_armed = false;
        self.expire_requests_of_turn(None);
        self.end_startup_phase();
        self.set_status("stopped");
        self.set_recovery(None);
        let _ = self.flush().await;
    }
}
