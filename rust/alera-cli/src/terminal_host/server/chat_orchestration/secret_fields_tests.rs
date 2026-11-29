use std::path::Path;

use serde_json::json;

use crate::terminal_host::diagnostics::redaction::redact;

use super::secret_fields::{CANCELLED_NOTE, DECLINED_NOTE};
use super::test_support::{human, wait_idle, TestHarness};

/// Synthetic, and long enough for the log redaction to register them.
const USER: &str = "synthetic-user-name-0042";
const PASS: &str = "synthetic-pass-value-0042";
const PASTED: &str = "  synthetic-pasted-value-0042 ";

/// Whether any stored file outside the delivered secret files holds `value`.
fn leaked_into(directory: &Path, value: &str) -> bool {
    let mut stack = vec![directory.to_owned()];
    while let Some(path) = stack.pop() {
        if path.ends_with("files") {
            continue;
        }
        if path.is_dir() {
            stack.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path()),
            );
        } else if let Ok(bytes) = std::fs::read(&path) {
            if bytes
                .windows(value.len())
                .any(|window| window == value.as_bytes())
            {
                return true;
            }
        }
    }
    false
}

#[tokio::test]
async fn a_multi_value_card_saves_one_file_per_field_and_nothing_else() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&chat, "live", "Sign in.").await;
    let agent = harness.agent(&chat).await;

    let pending = harness
        .service
        .handle(
            "requestSecret",
            &json!({"label": "Staging login", "reason": "To sign in.",
                "url": "https://staging.example.com/login",
                "fields": [{"name": "user", "label": "User", "secret": false},
                    {"name": "pass", "label": "Password", "placeholder": "hunter2"}]}),
            &agent,
        )
        .await
        .unwrap();
    let request = pending["requestId"].as_str().unwrap().to_owned();
    let snapshot = harness.runtime.snapshot(&chat).await.unwrap();
    let card = &snapshot["pendingRequests"][0];
    assert_eq!(card["questions"].as_array().unwrap().len(), 2);
    assert_eq!(card["questions"][0]["id"], "user");
    assert_eq!(card["questions"][0]["masked"], false);
    assert_eq!(
        card["questions"][0]["url"],
        "https://staging.example.com/login"
    );
    assert_eq!(card["questions"][1]["placeholder"], "hunter2");

    // Every field is required, and only the card's fields are accepted.
    for values in [
        json!({"user": USER}),
        json!({"user": USER, "pass": PASS, "other": PASS}),
    ] {
        assert!(harness
            .service
            .provide_secret(
                &json!({"chatId": chat, "runtimeRequestId": request, "values": values}),
                human("desktop").ctx,
            )
            .await
            .is_err());
    }
    let provided = harness
        .service
        .provide_secret(
            &json!({"chatId": chat, "runtimeRequestId": request,
                "values": {"user": USER, "pass": PASS}}),
            human("desktop").ctx,
        )
        .await
        .unwrap();
    assert_eq!(provided, json!({"status": "saved"}));
    let saved = harness
        .service
        .handle(
            "requestSecret",
            &json!({"secretRequestId": request}),
            &agent,
        )
        .await
        .unwrap();
    assert_eq!(saved["delivery"], "file");
    let files = saved["files"].as_object().unwrap();
    assert!(std::fs::read_to_string(files["user"].as_str().unwrap()).unwrap() == USER);
    assert!(std::fs::read_to_string(files["pass"].as_str().unwrap()).unwrap() == PASS);

    let snapshot = harness.runtime.snapshot(&chat).await.unwrap().to_string();
    assert!(!snapshot.contains(USER) && !snapshot.contains(PASS));
    assert!(!redact(&format!("login {USER} {PASS}")).contains(PASS));
    assert!(!redact(&format!("login {USER}")).contains(USER));
    let harness = harness.restart().await;
    assert!(!leaked_into(harness.directory.path(), USER));
    assert!(!leaked_into(harness.directory.path(), PASS));
    harness.finish().await;
}

#[tokio::test]
async fn a_pasted_value_goes_to_a_file_with_no_card() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&chat, "live", "Here it is.").await;
    let agent = harness.agent(&chat).await;
    let saved = harness
        .service
        .handle("requestSecret", &json!({"value": PASTED}), &agent)
        .await
        .unwrap();
    assert_eq!(saved["status"], "saved");
    // Whitespace in a password matters, so the value is kept as given.
    assert!(std::fs::read_to_string(saved["file"].as_str().unwrap()).unwrap() == PASTED);
    let snapshot = harness.runtime.snapshot(&chat).await.unwrap();
    assert!(snapshot["pendingRequests"].as_array().unwrap().is_empty());
    assert!(!snapshot.to_string().contains(PASTED.trim()));
    assert!(!redact(&format!("pasted {}", PASTED.trim())).contains(PASTED.trim()));
    for refused in [
        json!({"value": PASTED, "delivery": "ref"}),
        json!({"value": PASTED, "fields": [{"name": "a", "label": "A"}]}),
        json!({"label": "Token", "reason": "Deploy", "url": "ftp://example.com"}),
        json!({"label": "Token", "reason": "Deploy", "delivery": "ref",
            "fields": [{"name": "a", "label": "A"}]}),
    ] {
        assert!(harness
            .service
            .handle("requestSecret", &refused, &agent)
            .await
            .is_err());
    }
    let harness = harness.restart().await;
    assert!(!leaked_into(harness.directory.path(), PASTED.trim()));
    harness.finish().await;
}

#[tokio::test]
async fn answers_that_save_nothing_carry_a_note() {
    let harness = TestHarness::new().await;
    let chat = harness.create_chat("ws-a", "auto").await;
    harness.send_human(&chat, "live", "Deploy it.").await;
    let agent = harness.agent(&chat).await;
    let ask = json!({"label": "Deploy token", "reason": "To deploy."});
    let declined = harness
        .service
        .handle("requestSecret", &ask, &agent)
        .await
        .unwrap()["requestId"]
        .as_str()
        .unwrap()
        .to_owned();
    harness
        .service
        .provide_secret(
            &json!({"chatId": chat, "runtimeRequestId": declined, "action": "decline"}),
            human("desktop").ctx,
        )
        .await
        .unwrap();
    let answer = harness
        .service
        .handle(
            "requestSecret",
            &json!({"secretRequestId": declined}),
            &agent,
        )
        .await
        .unwrap();
    assert_eq!(answer, json!({"status": "declined", "note": DECLINED_NOTE}));

    let cancelled = harness
        .service
        .handle("requestSecret", &ask, &agent)
        .await
        .unwrap()["requestId"]
        .as_str()
        .unwrap()
        .to_owned();
    let control = harness.control(&chat).await;
    control.complete(1, "Gave up.");
    wait_idle(&harness, &chat).await;
    // The card closed with its turn; the agent asks about it in the next one.
    harness.send_human(&chat, "again", "Try again.").await;
    let agent = harness.agent(&chat).await;
    let answer = harness
        .service
        .handle(
            "requestSecret",
            &json!({"secretRequestId": cancelled}),
            &agent,
        )
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({"status": "cancelled", "note": CANCELLED_NOTE})
    );
    harness.finish().await;
}
