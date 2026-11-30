use std::time::Duration;

use alera_provider_protocol::EventKind;
use serde_json::{json, Value};

use super::super::commands::{CallerCtx, ChatOp};
use crate::terminal_host::server::chat_orchestration::test_support::TestHarness;

async fn rename(harness: &TestHarness, chat: &str, title: &str) {
    harness
        .runtime
        .command(
            chat,
            ChatOp::Rename {
                title: title.into(),
            },
            CallerCtx::runtime(),
            None,
        )
        .await
        .unwrap();
}

async fn wait_for_title(harness: &TestHarness, chat: &str, expected: &str) -> Value {
    let mut last = Value::Null;
    let reached = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            last = harness.runtime.snapshot(chat).await.unwrap();
            if last["title"] == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(
        reached.is_ok(),
        "title stayed {}, expected {expected}",
        last["title"]
    );
    last
}

#[tokio::test]
async fn renames_reach_the_native_session_once_and_native_renames_respect_a_person() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "approval-required").await;
    harness.send_human(&chat, "first", "Count the files").await;
    let control = harness.control(&chat).await;
    control.wait_turns(1).await;

    rename(&harness, &chat, "Alpha").await;
    rename(&harness, &chat, "Alpha").await;
    assert_eq!(*control.renames.lock().unwrap(), vec!["Alpha".to_owned()]);

    // An agent's own rename never replaces a title a person set.
    control.event(
        EventKind::ThreadMetadataUpdated,
        1,
        json!({"nativeTitle": "Beta"}),
    );
    control.event(
        EventKind::ThreadMetadataUpdated,
        1,
        json!({"nativeTitle": "Gamma", "nativeTitleSource": "command"}),
    );
    let renamed = wait_for_title(&harness, &chat, "Gamma").await;
    assert_eq!(renamed["titleSource"], "user");

    // The native session already holds the title its own command set.
    control.event(EventKind::TurnCompleted, 1, json!({"state": "completed"}));
    tokio::time::timeout(Duration::from_secs(5), async {
        while !harness.runtime.snapshot(&chat).await.unwrap()["session"]["activeTurnId"].is_null() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(*control.renames.lock().unwrap(), vec!["Alpha".to_owned()]);
    harness.finish().await;
}
