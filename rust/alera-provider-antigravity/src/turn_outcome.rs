//! Reads how an Antigravity turn really ended from the session's own log,
//! after T3 Code's `watchAntigravityPromptOutcome`: before a prompt, the last
//! step of `antigravity-acp/conversations/<session>.db`; when the turn ends
//! as completed (or as a typed `refusal`), the last step the prompt added.
//! An error step there fails the turn with the error it records.

use crate::session_db::{managed_file, open};
use crate::turn_failure::{turn_failure, TurnFailure};
use alera_provider_protocol::{EventKind, ProviderEvent, TurnStatus};
use serde_json::{json, Value};
use sqlx::Row;
use std::path::{Path, PathBuf};

// CORTEX_STEP_TYPE_ERROR_MESSAGE and CORTEX_STEP_TYPE_PLANNER_RESPONSE.
const ERROR_STEP_TYPE: i64 = 17;
const PLANNER_RESPONSE_STEP_TYPE: i64 = 15;
// The harness error text leads the payload; a Go stack trace follows it.
const MAX_ERROR_PAYLOAD_BYTES: i64 = 16_384;

/// A prompt whose outcome is checked when its turn ends.
#[derive(Debug, Clone)]
pub(crate) struct OutcomeWatch {
    turn_id: String,
    root: PathBuf,
    session_id: String,
    start_index: i64,
}

fn segments(session_id: &str) -> [String; 3] {
    [
        "antigravity-acp".into(),
        "conversations".into(),
        format!("{session_id}.db"),
    ]
}

fn database(root: &Path, session_id: &str) -> Option<PathBuf> {
    let segments = segments(session_id);
    managed_file(root, &segments.each_ref().map(String::as_str))
}

/// Records where the session's log ends before the prompt of `turn_id`.
/// `None` when the log is not provably this session's own file.
pub(crate) async fn watch(root: &Path, session_id: &str, turn_id: &str) -> Option<OutcomeWatch> {
    if session_id.is_empty()
        || !session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return None;
    }
    let start_index = match database(root, session_id) {
        Some(path) => last_index(&path).await?,
        // A prompt may create the log; a foreign entry at its path may not.
        None if std::fs::symlink_metadata(
            segments(session_id)
                .iter()
                .fold(root.to_path_buf(), |path, part| path.join(part)),
        )
        .is_err() =>
        {
            -1
        }
        None => return None,
    };
    Some(OutcomeWatch {
        turn_id: turn_id.to_owned(),
        root: root.to_owned(),
        session_id: session_id.to_owned(),
        start_index,
    })
}

async fn last_index(path: &Path) -> Option<i64> {
    let mut connection = open(path).await?;
    if !has_steps(&mut connection).await? {
        return Some(-1);
    }
    let row = sqlx::query("SELECT max(idx) AS idx FROM steps")
        .fetch_one(&mut connection)
        .await
        .ok()?;
    Some(row.try_get::<Option<i64>, _>("idx").ok()?.unwrap_or(-1))
}

async fn has_steps(connection: &mut sqlx::SqliteConnection) -> Option<bool> {
    sqlx::query("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'steps'")
        .fetch_optional(connection)
        .await
        .ok()
        .map(|row| row.is_some())
}

struct LastStep {
    step_type: i64,
    payload: Option<Vec<u8>>,
    reached_model: bool,
}

async fn last_step_after(path: &Path, index: i64) -> Option<LastStep> {
    let mut connection = open(path).await?;
    if !has_steps(&mut connection).await? {
        return None;
    }
    let row = sqlx::query(
        "SELECT step_type, substr(step_payload, 1, ?) AS payload FROM steps WHERE idx > ? ORDER BY idx DESC LIMIT 1",
    )
    .bind(MAX_ERROR_PAYLOAD_BYTES)
    .bind(index)
    .fetch_optional(&mut connection)
    .await
    .ok()??;
    let reached_model = sqlx::query("SELECT 1 FROM steps WHERE idx > ? AND step_type = ? LIMIT 1")
        .bind(index)
        .bind(PLANNER_RESPONSE_STEP_TYPE)
        .fetch_optional(&mut connection)
        .await
        .ok()
        .flatten()
        .is_some();
    Some(LastStep {
        step_type: row.try_get("step_type").ok()?,
        payload: row.try_get::<Option<Vec<u8>>, _>("payload").ok().flatten(),
        reached_model,
    })
}

impl OutcomeWatch {
    pub(crate) fn turn_id(&self) -> &str {
        &self.turn_id
    }

    pub(crate) fn for_turn(mut self, turn_id: &str) -> Self {
        self.turn_id = turn_id.to_owned();
        self
    }

    /// Fails `event`, the end of the watched turn, when the session log
    /// shows it stopped on an error.
    pub(crate) async fn settle(&self, event: &mut ProviderEvent) {
        if event.kind != EventKind::TurnCompleted {
            return;
        }
        let state = event.payload.get("state").and_then(Value::as_str);
        let stop_reason = event
            .payload
            .get("stopReason")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let completed = state == Some("completed");
        if !completed && stop_reason.as_deref() != Some("refusal") {
            return;
        }
        let step = match database(&self.root, &self.session_id) {
            Some(path) => last_step_after(&path, self.start_index).await,
            None => None,
        };
        let error_text = step
            .as_ref()
            .filter(|step| step.step_type == ERROR_STEP_TYPE)
            .map(|step| {
                String::from_utf8_lossy(step.payload.as_deref().unwrap_or_default()).into_owned()
            });
        let reached = step.as_ref().is_some_and(|step| step.reached_model);
        if let Some(failure) = turn_failure(
            stop_reason.as_deref(),
            error_text.as_deref(),
            reached,
            chrono::Utc::now(),
        ) {
            fail(&mut event.payload, failure);
        }
    }
}

fn fail(payload: &mut Value, failure: TurnFailure) {
    payload["state"] = json!(TurnStatus::Failed);
    payload["errorMessage"] = Value::String(failure.message);
    payload["error"] = json!({"code": failure.code, "data": {"retryable": failure.retryable}});
    if !failure.class.is_unknown() {
        payload["failureClass"] = serde_json::to_value(failure.class).unwrap_or_default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_provider_protocol::ProviderKind;
    use sqlx::{ConnectOptions, Connection};

    const SESSION: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    async fn steps_db(root: &Path) -> sqlx::SqliteConnection {
        let dir = root.join("antigravity-acp/conversations");
        std::fs::create_dir_all(&dir).unwrap();
        let mut connection = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(dir.join(format!("{SESSION}.db")))
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::query("CREATE TABLE steps (idx INTEGER, step_type INTEGER, step_payload BLOB)")
            .execute(&mut connection)
            .await
            .unwrap();
        connection
    }

    async fn step(connection: &mut sqlx::SqliteConnection, idx: i64, kind: i64, payload: &str) {
        sqlx::query("INSERT INTO steps VALUES (?, ?, ?)")
            .bind(idx)
            .bind(kind)
            .bind(payload.as_bytes().to_vec())
            .execute(connection)
            .await
            .unwrap();
    }

    fn completed() -> ProviderEvent {
        ProviderEvent::new(
            ProviderKind::Other("antigravity".into()),
            "agy",
            "thread",
            EventKind::TurnCompleted,
            json!({"state":"completed","stopReason":"end_turn"}),
            None,
        )
    }

    #[tokio::test]
    async fn an_error_step_the_prompt_added_fails_its_completed_turn() {
        let root = tempfile::tempdir().unwrap();
        let mut db = steps_db(root.path()).await;
        step(
            &mut db,
            0,
            ERROR_STEP_TYPE,
            "Error 500, Message: old, Status: INTERNAL",
        )
        .await;
        let watch = watch(root.path(), SESSION, "turn:1").await.unwrap();
        let mut event = completed();
        watch.settle(&mut event).await;
        assert_eq!(
            event.payload["state"], "completed",
            "an earlier error is not this turn's"
        );
        step(&mut db, 1, PLANNER_RESPONSE_STEP_TYPE, "").await;
        step(
            &mut db,
            2,
            ERROR_STEP_TYPE,
            "Error 503, Message: overloaded, Status: UNAVAILABLE",
        )
        .await;
        db.close().await.unwrap();
        watch.settle(&mut event).await;
        assert_eq!(event.payload["state"], "failed");
        assert_eq!(event.payload["errorMessage"], "overloaded");
        assert_eq!(event.payload["error"]["code"], "UNAVAILABLE");
        assert_eq!(event.payload["error"]["data"]["retryable"], true);
        event.validate().unwrap();
    }

    #[tokio::test]
    async fn a_missing_log_is_watched_from_its_start_and_a_link_is_not() {
        let root = tempfile::tempdir().unwrap();
        let watched = watch(root.path(), SESSION, "turn:1").await.unwrap();
        assert_eq!(watched.start_index, -1);
        assert!(watch(root.path(), "../x", "turn:1").await.is_none());
        #[cfg(unix)]
        {
            let dir = root.path().join("antigravity-acp/conversations");
            std::fs::create_dir_all(&dir).unwrap();
            std::os::unix::fs::symlink("/etc/hosts", dir.join(format!("{SESSION}.db"))).unwrap();
            assert!(watch(root.path(), SESSION, "turn:1").await.is_none());
        }
    }
}
