//! Antigravity sub-agents followed through their own records, after T3
//! Code's Antigravity adapter (`43b37b6d3c`, `8bf40d6c61`, `83b6c4cd13`):
//! agy 1.5 children outlive the `invoke_subagent` or `swarm add` call that
//! launched them and report no end over ACP. A launched sub-agent stays
//! running when its call ends; its transcript is polled into items under
//! the call (every 1, 2, then 5 seconds while nothing changes); and it ends
//! when a reply or the turn ends and its records show it no longer at work
//! (reported, gone idle, killed or parked). One still at work when its turn
//! completes is held as awaited work, keeping the chat working. A failed or
//! stopped turn, or Stop, ends the rest as stopped.

use crate::child_events::{Drain, Target};
use crate::child_records::{children_at_work, Launch};
use alera_provider_protocol::{EventKind, ProviderEvent, ProviderKind};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const POLL: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
];
/// A child can report idle before its transcript records the closing reply.
const TRAILING_POLL_MS: [u64; 10] = [
    500, 1_000, 1_500, 2_000, 2_000, 3_000, 4_000, 5_000, 5_000, 6_000,
];
const MAX_TRACKED: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    /// Ended; its transcript is read until it closes on a reply.
    Trailing(usize),
}

#[derive(Debug)]
struct Tracked {
    call: String,
    title: Option<String>,
    launch: Launch,
    child_session: Option<String>,
    model: Option<String>,
    turn: Option<String>,
    phase: Phase,
    /// Its launching call ended; only its records say when it does.
    call_done: bool,
    held: bool,
    idle_step: usize,
    due: Instant,
    drain: Drain,
}

pub(crate) struct ChildWork {
    root: Option<PathBuf>,
    provider: ProviderKind,
    instance: String,
    tracked: Vec<Tracked>,
}

fn text(payload: &Value, key: &str) -> Option<String> {
    payload
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// A sub-agent task the ACP Antigravity flavor reports for a launching call.
fn subagent_call(event: &ProviderEvent) -> Option<String> {
    if !matches!(
        event.kind,
        EventKind::TaskStarted | EventKind::TaskUpdated | EventKind::TaskCompleted
    ) || event.payload.get("taskType").is_some()
    {
        return None;
    }
    let call = text(&event.payload, "taskId")?;
    let named = event.payload.pointer("/nativeTask/nativeToolCallId");
    (named.and_then(Value::as_str) == Some(call.as_str())).then_some(call)
}

fn is_reply_end(kind: &EventKind) -> bool {
    match kind {
        EventKind::ThreadTokenUsageUpdated => true,
        EventKind::Unknown(name) => name == "acp.session-update.usage_update",
        _ => false,
    }
}

impl ChildWork {
    pub(crate) fn new(root: Option<PathBuf>, provider: ProviderKind, instance: String) -> Self {
        Self {
            root,
            provider,
            instance,
            tracked: Vec::new(),
        }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.root.is_some()
    }

    pub(crate) fn clear(&mut self) {
        self.tracked.clear();
    }

    /// Whether a sub-agent still works, so a silent prompt waits on it.
    pub(crate) fn working(&self) -> bool {
        self.tracked.iter().any(|t| t.phase == Phase::Running)
    }

    /// How long until the next read is due; `None` with nothing to follow.
    pub(crate) fn next_tick(&self, now: Instant) -> Option<Duration> {
        let due = self.tracked.iter().map(|t| t.due).min()?;
        Some(
            due.saturating_duration_since(now)
                .max(Duration::from_millis(50)),
        )
    }

    pub(crate) fn due(&self, now: Instant) -> bool {
        self.tracked.iter().any(|t| t.due <= now)
    }

    /// Follows the sub-agent task events of `event` and returns whether to
    /// pass it on and the events that follow it.
    pub(crate) fn observe(
        &mut self,
        event: &ProviderEvent,
        session: &str,
    ) -> (bool, Vec<ProviderEvent>) {
        let Some(root) = self.root.clone() else {
            return (true, Vec::new());
        };
        if let Some(call) = subagent_call(event) {
            return self.observe_task(event, call);
        }
        let thread = event.thread_id.clone();
        if is_reply_end(&event.kind) {
            return (true, self.end_idle(&root, session, &thread, false));
        }
        if event.kind != EventKind::TurnCompleted {
            return (true, Vec::new());
        }
        let completed = event.payload.get("state").and_then(Value::as_str) == Some("completed");
        if !completed && event.payload.get("childTurnsContinue") != Some(&Value::Bool(true)) {
            return (true, self.end_all(&root, session, &thread, "stopped"));
        }
        let mut follow = self.end_idle(&root, session, &thread, true);
        let turn = event.turn_id.clone();
        for index in 0..self.tracked.len() {
            let tracked = &mut self.tracked[index];
            if tracked.phase == Phase::Running && !tracked.held {
                tracked.held = true;
                tracked.turn = turn.clone().or(tracked.turn.take());
                let held = &self.tracked[index];
                follow.push(self.task_event(held, &thread, EventKind::TaskStarted, "running"));
            }
        }
        (true, follow)
    }

    fn observe_task(&mut self, event: &ProviderEvent, call: String) -> (bool, Vec<ProviderEvent>) {
        let status = text(&event.payload, "status").unwrap_or_default();
        let index = self.tracked.iter().position(|t| t.call == call);
        if event.kind == EventKind::TaskCompleted {
            let Some(index) = index else {
                return (true, Vec::new());
            };
            if self.tracked[index].phase != Phase::Running {
                return (false, Vec::new());
            }
            if status == "completed" {
                // The call ended; the child it launched goes on.
                let tracked = &mut self.tracked[index];
                tracked.call_done = true;
                tracked.due = Instant::now();
                return (false, Vec::new());
            }
            self.tracked.remove(index);
            return (true, Vec::new());
        }
        let tracked = match index {
            Some(index) => &mut self.tracked[index],
            None if self.tracked.len() < MAX_TRACKED => {
                self.tracked.push(Tracked {
                    call: call.clone(),
                    title: None,
                    launch: Launch {
                        role: String::new(),
                        prompt: String::new(),
                    },
                    child_session: None,
                    model: None,
                    turn: None,
                    phase: Phase::Running,
                    call_done: false,
                    held: false,
                    idle_step: 0,
                    due: Instant::now(),
                    drain: Drain::default(),
                });
                self.tracked.last_mut().expect("pushed above")
            }
            None => return (true, Vec::new()),
        };
        let payload = &event.payload;
        tracked.title = text(payload, "description").or(tracked.title.take());
        tracked.launch.role = tracked.title.clone().unwrap_or_default();
        if let Some(prompt) = text(payload, "prompt") {
            tracked.launch.prompt = prompt;
        }
        tracked.child_session = text(payload, "childSessionId").or(tracked.child_session.take());
        tracked.model = text(payload, "model").or(tracked.model.take());
        tracked.turn = event.turn_id.clone().or(tracked.turn.take());
        (true, Vec::new())
    }

    /// Reads what is due: running sub-agents' transcripts, the records of
    /// those whose call ended, and the trailing reads of ended ones.
    pub(crate) fn tick(&mut self, session: &str, thread: &str, now: Instant) -> Vec<ProviderEvent> {
        let Some(root) = self.root.clone() else {
            return Vec::new();
        };
        let mut events = Vec::new();
        let mut index = 0;
        while index < self.tracked.len() {
            let tracked = &mut self.tracked[index];
            if tracked.due > now {
                index += 1;
                continue;
            }
            match tracked.phase {
                Phase::Running => {
                    let read = read(
                        &root,
                        session,
                        thread,
                        tracked,
                        &self.provider,
                        &self.instance,
                        false,
                    );
                    tracked.idle_step = if read.is_empty() {
                        (tracked.idle_step + 1).min(POLL.len() - 1)
                    } else {
                        0
                    };
                    tracked.due = now + POLL[tracked.idle_step];
                    events.extend(read);
                }
                Phase::Trailing(step) => {
                    events.extend(read(
                        &root,
                        session,
                        thread,
                        tracked,
                        &self.provider,
                        &self.instance,
                        true,
                    ));
                    if tracked.drain.replies_settled() || step + 1 >= TRAILING_POLL_MS.len() {
                        self.tracked.remove(index);
                        continue;
                    }
                    tracked.phase = Phase::Trailing(step + 1);
                    tracked.due = now + Duration::from_millis(TRAILING_POLL_MS[step + 1]);
                }
            }
            index += 1;
        }
        events.extend(self.end_idle(&root, session, thread, false));
        events
    }

    /// Ends the sub-agents whose call ended (all running ones when `turn_end`)
    /// that the records no longer show at work.
    fn end_idle(
        &mut self,
        root: &std::path::Path,
        session: &str,
        thread: &str,
        turn_end: bool,
    ) -> Vec<ProviderEvent> {
        let asked: Vec<String> = self
            .tracked
            .iter()
            .filter(|t| t.phase == Phase::Running && (t.call_done || turn_end))
            .map(|t| t.call.clone())
            .collect();
        if asked.is_empty() {
            return Vec::new();
        }
        let at_work = children_at_work(root, session, &asked);
        let ended: Vec<String> = asked
            .into_iter()
            .filter(|call| !at_work.contains(call))
            .collect();
        let mut events = Vec::new();
        for call in ended {
            events.extend(self.end(root, session, thread, &call, "completed"));
        }
        events
    }

    fn end_all(
        &mut self,
        root: &std::path::Path,
        session: &str,
        thread: &str,
        status: &str,
    ) -> Vec<ProviderEvent> {
        let calls: Vec<String> = self
            .tracked
            .iter()
            .filter(|t| t.phase == Phase::Running)
            .map(|t| t.call.clone())
            .collect();
        let mut events = Vec::new();
        for call in calls {
            events.extend(self.end(root, session, thread, &call, status));
        }
        events
    }

    /// Ends one sub-agent: a final read, then its `task.completed`. A
    /// completed one keeps reading until its closing reply lands.
    fn end(
        &mut self,
        root: &std::path::Path,
        session: &str,
        thread: &str,
        call: &str,
        status: &str,
    ) -> Vec<ProviderEvent> {
        let Some(index) = self.tracked.iter().position(|t| t.call == call) else {
            return Vec::new();
        };
        let tracked = &mut self.tracked[index];
        let mut events = read(
            root,
            session,
            thread,
            tracked,
            &self.provider,
            &self.instance,
            true,
        );
        events.push(self.task_event(
            &self.tracked[index],
            thread,
            EventKind::TaskCompleted,
            status,
        ));
        let tracked = &mut self.tracked[index];
        if status == "completed" && !tracked.drain.replies_settled() {
            tracked.phase = Phase::Trailing(0);
            tracked.due = Instant::now() + Duration::from_millis(TRAILING_POLL_MS[0]);
        } else {
            self.tracked.remove(index);
        }
        events
    }

    /// Stops following one sub-agent (Stop with no turn running) and
    /// returns its `task.completed`; `None` for a task it does not follow.
    pub(crate) fn stop(
        &mut self,
        session: &str,
        thread: &str,
        task_id: &str,
    ) -> Option<Vec<ProviderEvent>> {
        let root = self.root.clone()?;
        let running = self
            .tracked
            .iter()
            .any(|t| t.call == task_id && t.phase == Phase::Running);
        running.then(|| self.end(&root, session, thread, task_id, "stopped"))
    }

    fn task_event(
        &self,
        tracked: &Tracked,
        thread: &str,
        kind: EventKind,
        status: &str,
    ) -> ProviderEvent {
        let mut payload = json!({
            "taskId": tracked.call,
            "description": tracked.title,
            "status": status,
            "nativeTask": {
                "nativeTaskId": tracked.call,
                "nativeToolCallId": tracked.call,
                "childNativeThreadIds": tracked.drain.children,
                "status": status,
            },
        });
        if let Some(model) = &tracked.model {
            payload["model"] = json!(model);
        }
        if kind == EventKind::TaskStarted {
            payload["prompt"] = json!(tracked.launch.prompt);
            payload["awaited"] = Value::Bool(true);
        } else if let Some(answer) = &tracked.drain.answer {
            payload["summary"] = json!(answer);
        }
        let target = Target {
            provider: &self.provider,
            instance: &self.instance,
            thread,
            turn: tracked.turn.as_deref(),
            call: &tracked.call,
        };
        target.event(kind, payload)
    }
}

fn read(
    root: &std::path::Path,
    session: &str,
    thread: &str,
    tracked: &mut Tracked,
    provider: &ProviderKind,
    instance: &str,
    finalize: bool,
) -> Vec<ProviderEvent> {
    let target = Target {
        provider,
        instance,
        thread,
        turn: tracked.turn.as_deref(),
        call: &tracked.call,
    };
    tracked.drain.read(
        root,
        session,
        tracked.child_session.as_deref(),
        &tracked.launch,
        &target,
        finalize,
    )
}
