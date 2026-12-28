use serde_json::json;

use super::super::service::NullOrchestrationEventSink;
use super::super::wake_pump::WakePump;
use super::*;

const FOREVER: Duration = Duration::from_secs(3600);
const DEADLINE: Duration = Duration::from_secs(5);

fn changed(chat_id: &str, delta: Value) -> ChatRuntimeEvent {
    ChatRuntimeEvent::Changed {
        chat_id: chat_id.into(),
        workspace_id: "workspace".into(),
        cursor: 1,
        delta,
    }
}

fn text() -> Value {
    json!({"textAppends": [{"itemId": "answer", "text": "more"}], "usage": {"totalTokens": 1}})
}

async fn wakes(guard: &MonitorGuard, every_change: bool) -> bool {
    tokio::time::timeout(
        Duration::from_millis(300),
        guard.wait(FOREVER, every_change),
    )
    .await
    .is_ok()
}

#[test]
fn only_output_and_usage_are_streamed_output() {
    for delta in [
        text(),
        json!({}),
        json!({"items": [{"itemId": "tool", "type": "command_execution"}]}),
    ] {
        assert!(only_streamed_output(&delta), "{delta}");
    }
    for delta in [
        json!({"session": {"status": "ready"}, "usage": {}}),
        json!({"turns": []}),
        json!({"requests": []}),
        json!({"queue": []}),
        json!({"archived": true}),
        json!({"removedItemIds": ["old"]}),
        json!({"aKeyOfANewerHost": 1, "textAppends": []}),
        // The message that names the task's turn.
        json!({"items": [{"type": "assistant_message"}, {"type": "user_message"}]}),
        json!({"items": null}),
        json!(null),
    ] {
        assert!(!only_streamed_output(&delta), "{delta}");
    }
}

#[tokio::test]
async fn a_wake_before_the_wait_is_kept_and_wakes_once() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    guard.begin_read(false);
    // The child changes while the monitor still reads it.
    let event = changed("child", json!({"session": {"status": "ready"}}));
    monitors.state().heard(&event);
    monitors.state().heard(&event);
    assert!(wakes(&guard, false).await);
    assert!(!wakes(&guard, false).await);
}

#[tokio::test]
async fn streamed_output_wakes_only_a_monitor_that_asks_for_every_change() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    guard.begin_read(false);
    monitors.state().heard(&changed("child", text()));
    assert!(!wakes(&guard, false).await);
    // Output that arrived during the read counts once every change does.
    assert!(wakes(&guard, true).await);
    guard.begin_read(false);
    assert!(!wakes(&guard, true).await);
    monitors.state().heard(&changed("other", text()));
    assert!(!wakes(&guard, true).await);
    monitors.state().heard(&changed("child", text()));
    assert!(wakes(&guard, true).await);
}

#[tokio::test]
async fn a_changing_child_is_not_read_more_often_than_the_poll_did() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    let started = Instant::now();
    for _ in 0..5 {
        monitors.wake_task("task");
        guard.wait(FOREVER, false).await;
    }
    assert!(started.elapsed() >= TASK_POLL * 5);
}

#[tokio::test]
async fn lost_events_wake_the_monitors_they_may_concern() {
    let monitors = Arc::<MonitorWakes>::default();
    let local = monitors.claim("local", "local-child").unwrap();
    let remote = monitors.claim("remote", "remote-child").unwrap();
    local.begin_read(false);
    remote.begin_read(true);
    let chats_changed = |workspace_id: Option<&str>| ChatRuntimeEvent::ChatsChanged {
        workspace_id: workspace_id.map(Into::into),
    };
    monitors.state().heard(&chats_changed(Some("workspace")));
    assert!(wakes(&remote, false).await);
    assert!(!wakes(&local, false).await);
    monitors.state().heard(&chats_changed(None));
    assert!(wakes(&remote, false).await);
    assert!(wakes(&local, false).await);
    monitors.state().heard(&ChatRuntimeEvent::Deleted {
        chat_id: "local-child".into(),
        workspace_id: "workspace".into(),
        discarded: false,
    });
    assert!(wakes(&local, false).await);
    assert!(!wakes(&remote, false).await);
}

#[tokio::test]
async fn a_published_task_change_wakes_its_task_and_those_its_parent_works_on() {
    let monitors = Arc::<MonitorWakes>::default();
    let changed = monitors.claim("changed", "child").unwrap();
    let held = monitors.claim("held", "parent").unwrap();
    let other = monitors.claim("other", "elsewhere").unwrap();
    let sink = WakingEventSink {
        wakes: monitors.clone(),
        events: Arc::new(NullOrchestrationEventSink),
    };
    sink.changed(json!({"taskId": "changed", "parentChatId": "parent"}))
        .await;
    assert!(wakes(&changed, false).await);
    assert!(wakes(&held, false).await);
    assert!(!wakes(&other, false).await);
}

#[tokio::test]
async fn the_end_of_a_bounded_wait_wakes_the_task_it_waited_on() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    let pump = Arc::<WakePump>::default();
    // A caller that goes away drops its wait without any task change.
    let wait = pump.begin_wait("task", &monitors);
    assert!(!wakes(&guard, false).await);
    drop(wait);
    assert!(!pump.wait_is_live("task"));
    assert!(wakes(&guard, false).await);
}

#[tokio::test]
async fn a_lagging_listener_wakes_every_monitor() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    let (sender, events) = broadcast::channel(1);
    for _ in 0..3 {
        sender.send(changed("other", text())).unwrap();
    }
    let events = monitors.start_listener(|| events).unwrap();
    let listener = {
        let monitors = monitors.clone();
        tokio::spawn(async move { monitors.listen(events).await })
    };
    assert!(wakes(&guard, false).await);
    listener.abort();
}

#[tokio::test]
async fn the_listener_ends_with_the_last_task_or_a_closed_stream_and_starts_again() {
    let monitors = Arc::<MonitorWakes>::default();
    let guard = monitors.claim("task", "child").unwrap();
    assert!(monitors.claim("task", "child").is_none());
    let (sender, _) = broadcast::channel(8);
    let events = monitors.start_listener(|| sender.subscribe()).unwrap();
    assert!(monitors.start_listener(|| sender.subscribe()).is_none());
    let listener = {
        let monitors = monitors.clone();
        tokio::spawn(async move { monitors.listen(events).await })
    };
    drop(guard);
    sender.send(changed("child", text())).unwrap();
    tokio::time::timeout(DEADLINE, listener)
        .await
        .unwrap()
        .unwrap();

    let _guard = monitors.claim("task", "child").unwrap();
    let events = monitors.start_listener(|| sender.subscribe()).unwrap();
    drop(sender);
    tokio::time::timeout(DEADLINE, monitors.listen(events))
        .await
        .unwrap();
    let (sender, _) = broadcast::channel(8);
    assert!(monitors.start_listener(|| sender.subscribe()).is_some());
}
