//! A prompt the agent accepted and then left silent, after T3 Code
//! `3f905cac2e` (`promptInactivityTimeout`) and `990f31cac2`. Once the
//! flavor's window passes with no output of the prompt while nothing waits
//! on the person, a tool or a child session, the turn fails with a
//! retryable error and asks the host to replace the agent's process.
//!
//! Host sleep is not silence. The wait runs in slices of at most a minute;
//! a check that comes more than a slice and a tolerance after the one before
//! it, by the monotonic or the wall clock, means the host slept (timers fire
//! late on wake, or pause while the wall clock jumps), and restarts the
//! window.

use crate::mapping::MappedIncoming;
use crate::prompt_lifecycle::TurnFrame;
use crate::runtime_response::acp_error;
use crate::AcpProvider;
use agent_client_protocol::AcpIncoming;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{EventKind, Provider, ProviderError, ProviderEvent, TurnStatus};
use serde_json::{json, Value};
use std::time::{Duration, SystemTime};
use tokio::time::Instant;

pub(crate) const PROMPT_INACTIVITY_SLICE: Duration = Duration::from_secs(60);
pub(crate) const HOST_SLEEP_TOLERANCE: Duration = Duration::from_secs(10);

/// Output of the running prompt. Session metadata and unknown updates do
/// not count, as in T3 Code.
const ACTIVITY_UPDATES: &[&str] = &[
    "agent_message",
    "agent_message_chunk",
    "agent_thought",
    "agent_thought_chunk",
    "tool_call",
    "tool_call_update",
    "tool_call_content_chunk",
    "terminal_output_chunk",
    "terminal_update",
    "plan",
    "plan_update",
    "plan_removed",
    "compaction_update",
    "compaction_summary_chunk",
];

/// A reading of both clocks.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Now {
    pub(crate) mono: Instant,
    pub(crate) wall: SystemTime,
}

impl Now {
    pub(crate) fn current() -> Self {
        Self {
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Armed {
    last_progress: Instant,
    last_check: Now,
}

#[derive(Debug, Default)]
pub(crate) struct PromptWatch {
    armed: Option<Armed>,
    /// How long a wait for the agent may last before `next_event` returns
    /// a tick, so a wrapper can poll work the agent reports only on disk.
    tick: Option<Duration>,
    /// A wrapper follows children the agent runs detached that still work.
    detached_children_working: bool,
}

/// The event kind `next_event` returns when a tick passed with no frame.
pub const ACP_TICK_EVENT: &str = "acp.tick";

impl PromptWatch {
    pub(crate) fn armed(&self) -> bool {
        self.armed.is_some()
    }

    /// Starts the window of a prompt just sent.
    pub(crate) fn arm(&mut self, now: Now) {
        self.armed = Some(Armed {
            last_progress: now.mono,
            last_check: now,
        });
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = None;
    }

    /// The prompt made progress: its window starts again.
    pub(crate) fn progress(&mut self, now: Now) {
        if let Some(armed) = self.armed.as_mut() {
            armed.last_progress = now.mono;
        }
    }

    /// Records a check of the window. One that comes longer than a slice and
    /// the tolerance after the last, by either clock, follows host sleep and
    /// restarts the window.
    pub(crate) fn check(&mut self, now: Now) {
        let Some(armed) = self.armed.as_mut() else {
            return;
        };
        let mono = now.mono.saturating_duration_since(armed.last_check.mono);
        let wall = now
            .wall
            .duration_since(armed.last_check.wall)
            .unwrap_or_default();
        if mono.max(wall) > PROMPT_INACTIVITY_SLICE + HOST_SLEEP_TOLERANCE {
            armed.last_progress = now.mono;
        }
        armed.last_check = now;
    }

    /// What is left of the window at `now`; `None` while unarmed.
    pub(crate) fn remaining(&self, timeout: Duration, now: Instant) -> Option<Duration> {
        let armed = self.armed?;
        Some((armed.last_progress + timeout).saturating_duration_since(now))
    }
}

/// Whether `incoming` is output of the running prompt or the agent asking
/// something, which restarts the window.
fn is_activity(incoming: &AcpIncoming) -> bool {
    match incoming {
        AcpIncoming::Notification { method, params, .. } => {
            crate::native_children_route::is_update_method(method)
                && params
                    .get("update")
                    .and_then(|update| update.get("sessionUpdate"))
                    .and_then(Value::as_str)
                    .is_some_and(|name| ACTIVITY_UPDATES.contains(&name))
        }
        AcpIncoming::Request(_) => true,
        AcpIncoming::Response(_) => false,
    }
}

// Returned by value and matched at once, so boxing the frame buys nothing.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Watched {
    Incoming(Option<AcpIncoming>),
    Silent,
    Tick,
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Makes `next_event` return an [`ACP_TICK_EVENT`] once `tick` passes
    /// with no frame; `None` waits for frames only.
    pub fn set_event_tick(&mut self, tick: Option<Duration>) {
        self.prompt_watch.tick = tick.filter(|tick| !tick.is_zero());
    }

    /// Children the agent runs detached still work, so a silent prompt
    /// waits on them rather than on nothing.
    pub fn set_detached_children_working(&mut self, working: bool) {
        self.prompt_watch.detached_children_working = working;
    }

    pub(crate) fn tick_event(&self) -> ProviderEvent {
        let thread = self
            .session
            .as_ref()
            .map(|session| session.thread_id.clone())
            .unwrap_or_default();
        let mut event = ProviderEvent::new(
            self.config.provider.clone(),
            self.config.provider_instance_id.clone(),
            thread,
            EventKind::Unknown(ACP_TICK_EVENT.into()),
            Value::Null,
            None,
        );
        event.turn_id = self
            .session
            .as_ref()
            .and_then(|session| session.active_turn_id.clone());
        event
    }

    /// The next frame, or `Silent` once the running prompt's window passed
    /// with nothing waiting that explains the silence, or `Tick`.
    pub(crate) async fn next_incoming_watched(&mut self) -> Result<Watched, ProviderError> {
        let tick = self.prompt_watch.tick;
        let Some(timeout) = self
            .config
            .prompt_inactivity_timeout
            .filter(|_| self.prompt_watch.armed())
        else {
            let Some(tick) = tick else {
                let incoming = self.client.next_incoming().await.map_err(acp_error)?;
                return Ok(Watched::Incoming(incoming));
            };
            return match tokio::time::timeout(tick, self.client.next_incoming()).await {
                Ok(incoming) => Ok(Watched::Incoming(incoming.map_err(acp_error)?)),
                Err(_) => Ok(Watched::Tick),
            };
        };
        loop {
            let now = Now::current();
            self.prompt_watch.check(now);
            let remaining = self
                .prompt_watch
                .remaining(timeout, now.mono)
                .unwrap_or(timeout);
            if remaining.is_zero() {
                if !self.prompt_inactivity_paused() {
                    return Ok(Watched::Silent);
                }
                self.prompt_watch.progress(now);
                continue;
            }
            let slice = remaining.min(PROMPT_INACTIVITY_SLICE);
            let ticks = tick.is_some_and(|tick| tick < slice);
            let slice = tick.filter(|_| ticks).unwrap_or(slice);
            match tokio::time::timeout(slice, self.client.next_incoming()).await {
                Ok(incoming) => {
                    let incoming = incoming.map_err(acp_error)?;
                    if incoming.as_ref().is_some_and(is_activity) {
                        self.prompt_watch.progress(Now::current());
                    }
                    return Ok(Watched::Incoming(incoming));
                }
                Err(_) if ticks => return Ok(Watched::Tick),
                Err(_) => {}
            }
        }
    }

    /// Whether the silence waits on someone: an open request, a running
    /// tool call or a working child session.
    fn prompt_inactivity_paused(&self) -> bool {
        if !self.pending_requests.is_empty()
            || self.children.any_running()
            || self.prompt_watch.detached_children_working
        {
            return true;
        }
        self.session.as_ref().is_some_and(|session| {
            self.tracked_tool_calls
                .has_open(&session.native_thread_id, session.active_turn_id.as_deref())
        })
    }

    /// Fails the silent prompt's turn, retryable, and asks the host to
    /// replace the agent before the next turn.
    pub(crate) fn retire_silent_prompt(&mut self) -> Result<Option<ProviderEvent>, ProviderError> {
        self.prompt_watch.disarm();
        let session = self.session.clone().ok_or(ProviderError::Closed)?;
        let timeout = self.config.prompt_inactivity_timeout.unwrap_or_default();
        let minutes = (timeout.as_secs() / 60).max(1);
        let unit = if minutes == 1 { "minute" } else { "minutes" };
        let agent = match self.config.flavor {
            crate::AcpFlavor::Antigravity => "Antigravity",
            crate::AcpFlavor::Grok => "Grok",
            _ => "The agent",
        };
        let message = format!(
            "{agent} sent nothing for {minutes} {unit}, so Alera stopped the turn and restarted the agent. Send a message to continue."
        );
        let mut event = ProviderEvent::new(
            self.kind(),
            self.config.provider_instance_id.clone(),
            session.thread_id.clone(),
            EventKind::TurnCompleted,
            json!({
                "state": TurnStatus::Failed,
                "stopReason": "inactive",
                "errorMessage": message,
                "error": {"code": null, "data": {"retryable": true}},
                "restartProvider": true,
            }),
            None,
        );
        event.turn_id = session.active_turn_id.clone();
        let mapped = MappedIncoming {
            event: event.clone(),
            pending: None,
        };
        event.validate()?;
        self.apply_mapped_state(&mapped, TurnFrame::Other);
        Ok(Some(event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(15 * 60);

    fn at(start: Now, mono: u64, wall: u64) -> Now {
        Now {
            mono: start.mono + Duration::from_secs(mono),
            wall: start.wall + Duration::from_secs(wall),
        }
    }

    #[test]
    fn the_window_runs_in_slices_and_progress_restarts_it() {
        let start = Now::current();
        let mut watch = PromptWatch::default();
        assert_eq!(watch.remaining(TIMEOUT, start.mono), None);
        watch.arm(start);
        for minute in 1..=15 {
            let now = at(start, minute * 60, minute * 60);
            watch.check(now);
        }
        assert_eq!(
            watch.remaining(TIMEOUT, at(start, 900, 900).mono),
            Some(Duration::ZERO)
        );
        watch.progress(at(start, 900, 900));
        assert_eq!(
            watch.remaining(TIMEOUT, at(start, 900, 900).mono),
            Some(TIMEOUT)
        );
    }

    #[test]
    fn a_gap_on_either_clock_is_host_sleep() {
        let start = Now::current();
        let mut watch = PromptWatch::default();
        watch.arm(start);
        watch.check(at(start, 60, 60));
        // Linux: the monotonic clock paused while the wall clock jumped.
        let woke = at(start, 61, 3600);
        watch.check(woke);
        assert_eq!(watch.remaining(TIMEOUT, woke.mono), Some(TIMEOUT));
        // macOS and Windows: the timer fired late on both clocks.
        let late = at(start, 61 + 7200, 3600 + 7200);
        watch.check(late);
        assert_eq!(watch.remaining(TIMEOUT, late.mono), Some(TIMEOUT));
        // A slice within the tolerance is not sleep.
        let next = at(start, 61 + 7200 + 70, 3600 + 7200 + 70);
        watch.check(next);
        assert_eq!(
            watch.remaining(TIMEOUT, next.mono),
            Some(TIMEOUT - Duration::from_secs(70))
        );
    }
}
