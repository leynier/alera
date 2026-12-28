//! What wakes the monitor of an open task, so it reads its child only when
//! something it decides on may have changed.
//!
//! One listener follows the chat runtime's events for every monitor and runs
//! only while a task is open. A wake that arrives while a monitor reads is
//! kept for its next wait, so no change falls between the two. Changes no
//! event reports are found by the caller's recheck.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::{broadcast, Notify};
use tokio::time::Instant;

use crate::terminal_host::server::agent_chat_runtime::ChatRuntimeEvent;

use super::service::OrchestrationEventSink;

/// The least time between two reads of one child, however often it changes,
/// and the pause before a step that failed is tried again.
pub(super) const TASK_POLL: Duration = Duration::from_millis(100);
/// How often a monitor reads its child when nothing woke it.
pub(super) const TASK_RECHECK: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct MonitorWakes {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    monitors: HashMap<String, Monitored>,
    listening: bool,
}

struct Monitored {
    child_chat_id: String,
    remote: bool,
    /// Streamed output wakes the monitor too.
    every_change: bool,
    /// Streamed output arrived since the monitor last started to read.
    skipped: bool,
    wake: Arc<Notify>,
}

/// A task's claim on its one monitor, released when the monitor ends or
/// never starts.
pub(super) struct MonitorGuard {
    wakes: Arc<MonitorWakes>,
    task_id: String,
    wake: Arc<Notify>,
}

impl MonitorWakes {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// The claim on `task_id`, unless a monitor already follows it.
    pub(super) fn claim(
        self: &Arc<Self>,
        task_id: &str,
        child_chat_id: &str,
    ) -> Option<MonitorGuard> {
        let mut state = self.state();
        if state.monitors.contains_key(task_id) {
            return None;
        }
        let wake = Arc::new(Notify::new());
        state.monitors.insert(
            task_id.to_owned(),
            Monitored {
                child_chat_id: child_chat_id.to_owned(),
                remote: false,
                every_change: false,
                skipped: false,
                wake: wake.clone(),
            },
        );
        Some(MonitorGuard {
            wakes: self.clone(),
            task_id: task_id.to_owned(),
            wake,
        })
    }

    /// The events the caller has to `listen` to, unless a listener runs.
    /// Subscribes under the lock, so every monitor claimed before reads its
    /// child with a subscription in place.
    pub(super) fn start_listener(
        &self,
        subscribe: impl FnOnce() -> broadcast::Receiver<ChatRuntimeEvent>,
    ) -> Option<broadcast::Receiver<ChatRuntimeEvent>> {
        let mut state = self.state();
        (!std::mem::replace(&mut state.listening, true)).then(subscribe)
    }

    /// Wakes monitors from `events` until no task is open.
    pub(super) async fn listen(&self, mut events: broadcast::Receiver<ChatRuntimeEvent>) {
        loop {
            let event = events.recv().await;
            let mut state = self.state();
            match event {
                Ok(event) => state.heard(&event),
                Err(broadcast::error::RecvError::Lagged(_)) => state.wake(|_| true),
                Err(broadcast::error::RecvError::Closed) => {
                    state.listening = false;
                    return;
                }
            }
            if state.monitors.is_empty() {
                state.listening = false;
                return;
            }
        }
    }

    pub(super) fn wake_task(&self, task_id: &str) {
        if let Some(monitor) = self.state().monitors.get(task_id) {
            monitor.wake.notify_one();
        }
    }

    /// Wakes the monitors of the tasks `child_chat_id` works on.
    pub(super) fn wake_child(&self, child_chat_id: &str) {
        self.state()
            .wake(|monitor| monitor.child_chat_id == child_chat_id);
    }
}

impl State {
    fn wake(&self, wanted: impl Fn(&Monitored) -> bool) {
        for monitor in self.monitors.values().filter(|monitor| wanted(monitor)) {
            monitor.wake.notify_one();
        }
    }

    fn heard(&mut self, event: &ChatRuntimeEvent) {
        match event {
            ChatRuntimeEvent::Changed { chat_id, delta, .. } => {
                let output = only_streamed_output(delta);
                for monitor in self.monitors.values_mut() {
                    if monitor.child_chat_id != *chat_id {
                        continue;
                    }
                    if output && !monitor.every_change {
                        monitor.skipped = true;
                    } else {
                        monitor.wake.notify_one();
                    }
                }
            }
            ChatRuntimeEvent::Deleted { chat_id, .. } => {
                self.wake(|monitor| monitor.child_chat_id == *chat_id);
            }
            // Events were lost: anywhere without a workspace, else on the
            // link of a remote host that came back.
            ChatRuntimeEvent::ChatsChanged { workspace_id } => {
                self.wake(|monitor| workspace_id.is_none() || monitor.remote);
            }
            ChatRuntimeEvent::PreferencesChanged { .. } | ChatRuntimeEvent::TabsChanged { .. } => {}
        }
    }
}

/// Whether a change carries nothing but agent output and token usage. A
/// monitor decides on the child's session, turns, requests and queue, and
/// finds its turn by the user message that started it; output only matters
/// to the settle, which reads it again. Any other key counts as a change.
fn only_streamed_output(delta: &Value) -> bool {
    delta.as_object().is_some_and(|delta| {
        delta.iter().all(|(key, value)| match key.as_str() {
            "textAppends" | "usage" => true,
            "items" => value
                .as_array()
                .is_some_and(|items| items.iter().all(|item| item["type"] != "user_message")),
            _ => false,
        })
    })
}

impl MonitorGuard {
    /// Called before the child is read, so what the read may miss is noticed.
    pub(super) fn begin_read(&self, remote: bool) {
        if let Some(monitor) = self.wakes.state().monitors.get_mut(&self.task_id) {
            monitor.remote = remote;
            monitor.skipped = false;
        }
    }

    /// Waits for a wake or for `pause`, and at least `TASK_POLL`. With
    /// `every_change`, streamed output since the last read is a wake too.
    pub(super) async fn wait(&self, pause: Duration, every_change: bool) {
        let earliest = Instant::now() + TASK_POLL;
        if let Some(monitor) = self.wakes.state().monitors.get_mut(&self.task_id) {
            monitor.every_change = every_change;
            if every_change && monitor.skipped {
                monitor.wake.notify_one();
            }
        }
        let _ = tokio::time::timeout(pause, self.wake.notified()).await;
        tokio::time::sleep_until(earliest).await;
    }
}

impl Drop for MonitorGuard {
    fn drop(&mut self) {
        self.wakes.state().monitors.remove(&self.task_id);
    }
}

/// Wakes the monitors a published task change concerns: the task's own, and
/// those of the tasks its parent chat works on, which it may hold open.
pub(super) struct WakingEventSink {
    pub wakes: Arc<MonitorWakes>,
    pub events: Arc<dyn OrchestrationEventSink>,
}

#[async_trait]
impl OrchestrationEventSink for WakingEventSink {
    async fn changed(&self, change: Value) {
        if let Some(task_id) = change["taskId"].as_str() {
            self.wakes.wake_task(task_id);
        }
        if let Some(parent) = change["parentChatId"].as_str() {
            self.wakes.wake_child(parent);
        }
        self.events.changed(change).await;
    }
}

#[cfg(test)]
#[path = "monitor_wakes_tests.rs"]
mod tests;
