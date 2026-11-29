//! Read-only access to the runtime's per-session SQLite database
//! (`antigravity-acp/conversations/<uuid>.db`), which `agy acp` 1.5 writes in
//! place of the 1.4 `.meta` sidecar.

use crate::proto;
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{ConnectOptions, Connection, Row};
use std::path::{Path, PathBuf};
use std::time::Duration;

// Field numbers of the runtime's TrajectoryMetadata proto in
// `trajectory_metadata_blob`, after T3 Code's `AntigravitySessionFiles.ts`.
const TRAJECTORY_WORKSPACES: u64 = 1;
const WORKSPACE_URI: u64 = 1;
const TRAJECTORY_SESSION_ID: u64 = 6;
const TRAJECTORY_WORKSPACE_URIS: u64 = 7;
const MAX_BLOB_BYTES: i64 = 1024 * 1024;

/// A plain file at its literal path below `root`: no component is a link,
/// so it cannot point at another session's database.
pub(crate) fn managed_file(root: &Path, segments: &[&str]) -> Option<PathBuf> {
    let root = std::fs::canonicalize(root).ok()?;
    let mut current = root.clone();
    for (index, segment) in segments.iter().enumerate() {
        current.push(segment);
        let meta = std::fs::symlink_metadata(&current).ok()?;
        let last = index + 1 == segments.len();
        if meta.file_type().is_symlink()
            || (if last {
                !meta.is_file()
            } else {
                !meta.is_dir()
            })
        {
            return None;
        }
    }
    Some(current)
}

/// Opens a database read-only, waiting briefly for a writer.
pub(crate) async fn open(path: &Path) -> Option<sqlx::SqliteConnection> {
    SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .busy_timeout(Duration::from_millis(100))
        .connect()
        .await
        .ok()
}

/// The workspace folders the session `id` records, when its database names
/// exactly one trajectory for that session.
pub(crate) async fn workspace_paths(root: &Path, id: &str) -> Option<Vec<PathBuf>> {
    let path = managed_file(
        root,
        &["antigravity-acp", "conversations", &format!("{id}.db")],
    )?;
    let mut connection = open(&path).await?;
    let rows =
        sqlx::query("SELECT data FROM trajectory_metadata_blob WHERE length(data) <= ? LIMIT 2")
            .bind(MAX_BLOB_BYTES)
            .fetch_all(&mut connection)
            .await
            .ok()?;
    let _ = connection.close().await;
    let [row] = rows.as_slice() else {
        return None;
    };
    let blob: Vec<u8> = row.try_get("data").ok()?;
    let (session, uris) = trajectory_ownership(&blob)?;
    if uris.is_empty() || session.is_some_and(|session| session != id) {
        return None;
    }
    uris.iter()
        .map(|uri| url::Url::parse(uri).ok()?.to_file_path().ok())
        .collect()
}

fn trajectory_ownership(blob: &[u8]) -> Option<(Option<String>, Vec<String>)> {
    let mut session = None;
    let mut uris = Vec::new();
    for (field, value) in proto::fields(blob)? {
        match field {
            TRAJECTORY_SESSION_ID if session.is_none() => {
                let text = std::str::from_utf8(value).ok()?.trim();
                if !text.is_empty() {
                    session = Some(text.to_owned());
                }
            }
            TRAJECTORY_WORKSPACES => {
                for (nested, uri) in proto::fields(value)? {
                    let uri = std::str::from_utf8(uri).ok()?.trim();
                    if nested == WORKSPACE_URI && !uri.is_empty() {
                        uris.push(uri.to_owned());
                    }
                }
            }
            TRAJECTORY_WORKSPACE_URIS => {
                let uri = std::str::from_utf8(value).ok()?.trim();
                if !uri.is_empty() {
                    uris.push(uri.to_owned());
                }
            }
            _ => {}
        }
    }
    Some((session, uris))
}

#[cfg(test)]
pub(crate) mod testkit {
    /// A length-delimited protobuf field.
    pub(crate) fn field(number: u64, value: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        push_varint(&mut bytes, number << 3 | 2);
        push_varint(&mut bytes, value.len() as u64);
        bytes.extend_from_slice(value);
        bytes
    }

    fn push_varint(bytes: &mut Vec<u8>, mut value: u64) {
        while value >= 0x80 {
            bytes.push((value as u8) | 0x80);
            value >>= 7;
        }
        bytes.push(value as u8);
    }

    /// Writes a session database whose trajectory names `session` and `cwd`.
    pub(crate) async fn write_session_db(path: &std::path::Path, session: &str, cwd: &str) {
        use sqlx::{ConnectOptions, Connection};
        let mut connection = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .connect()
            .await
            .unwrap();
        sqlx::query("CREATE TABLE trajectory_metadata_blob (data BLOB)")
            .execute(&mut connection)
            .await
            .unwrap();
        let uri = url::Url::from_file_path(cwd).unwrap().to_string();
        let mut blob = field(1, &field(1, uri.as_bytes()));
        blob.extend(field(6, session.as_bytes()));
        sqlx::query("INSERT INTO trajectory_metadata_blob (data) VALUES (?)")
            .bind(blob)
            .execute(&mut connection)
            .await
            .unwrap();
        connection.close().await.unwrap();
    }
}
