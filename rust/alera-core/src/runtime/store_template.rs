//! A migrated store that test binaries copy instead of migrating from empty.
//!
//! `alera-cli` tests open stores too, so `cfg(test)` is not enough, and a
//! Cargo feature for them would make `cargo test` and `cargo build` compile
//! this crate twice. Debug builds carry the code instead, and it only acts
//! inside a Cargo test binary: the `alera` binary that tests spawn, the
//! desktop app and every release build always run the migrations.
//!
//! The template is built once per test process by the code under test, so a
//! changed migration can never meet a stale copy. Only a directory without a
//! database is seeded: a test that prepares an older schema, or reopens its
//! store, still runs the real migrations.

use std::io::Write as _;
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{ensure, Result};
use tokio::sync::OnceCell;

use super::store::RUNTIME_DATABASE_FILE_NAME;
use super::RuntimeStore;

static TEMPLATE: OnceCell<Vec<u8>> = OnceCell::const_new();
static IN_TEST_BINARY: LazyLock<bool> =
    LazyLock::new(|| std::env::current_exe().is_ok_and(|path| is_test_binary(&path)));

/// Cargo runs test binaries from `deps` and leaves the final ones above it.
fn is_test_binary(executable: &Path) -> bool {
    executable
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|directory| directory == "deps")
}

/// Returns whether `path` was created from the template.
pub(super) async fn seed_new_store(path: &Path) -> Result<bool> {
    if !*IN_TEST_BINARY || path.exists() {
        return Ok(false);
    }
    let template = TEMPLATE.get_or_try_init(build_template).await?;
    let directory = path.parent().expect("a runtime database has a directory");
    // Another open of the same directory must never see a partial copy.
    // Temporary files are private, like the file a real open creates.
    let mut copy = tempfile::NamedTempFile::new_in(directory)?;
    copy.write_all(template)?;
    match copy.persist_noclobber(path) {
        Ok(_) => Ok(true),
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error.into()),
    }
}

async fn build_template() -> Result<Vec<u8>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join(RUNTIME_DATABASE_FILE_NAME);
    let store = RuntimeStore::open_and_migrate(directory.path(), &path, false).await?;
    store.pool().close().await;
    // Closing the last connection checkpoints the WAL into the database.
    ensure!(
        !path.with_extension("sqlite-wal").exists(),
        "the template store kept a WAL file, so a copy would be incomplete"
    );
    Ok(std::fs::read(path)?)
}

#[cfg(test)]
mod tests {
    use sqlx::Row as _;

    use super::*;

    async fn schema(store: &RuntimeStore) -> Vec<(String, String, String)> {
        sqlx::query(
            "SELECT type, name, COALESCE(sql, '') AS sql FROM sqlite_master ORDER BY type, name",
        )
        .fetch_all(store.pool())
        .await
        .unwrap()
        .into_iter()
        .map(|row| (row.get("type"), row.get("name"), row.get("sql")))
        .collect()
    }

    async fn metadata(store: &RuntimeStore) -> Vec<(String, String)> {
        sqlx::query("SELECT key, value FROM runtimeMetadata ORDER BY key")
            .fetch_all(store.pool())
            .await
            .unwrap()
            .into_iter()
            .map(|row| (row.get("key"), row.get("value")))
            .collect()
    }

    #[test]
    fn only_cargo_test_binaries_use_the_template() {
        assert!(*IN_TEST_BINARY);
        assert!(is_test_binary(Path::new("target/debug/deps/alera-0a1b2c")));
        assert!(!is_test_binary(Path::new("target/debug/alera")));
        assert!(!is_test_binary(Path::new(
            "/opt/alera/resources/alera/alera"
        )));
    }

    /// Runs every migration from an empty directory, without the template.
    #[tokio::test]
    async fn a_seeded_store_matches_one_migrated_from_empty() {
        let migrated_dir = tempfile::tempdir().unwrap();
        let path = migrated_dir.path().join(RUNTIME_DATABASE_FILE_NAME);
        let migrated = RuntimeStore::open_and_migrate(migrated_dir.path(), &path, false)
            .await
            .unwrap();
        let seeded_dir = tempfile::tempdir().unwrap();
        let seeded = RuntimeStore::open(seeded_dir.path()).await.unwrap();

        let expected = schema(&migrated).await;
        assert!(expected.iter().any(|(_, name, _)| name == "workspaces"));
        assert_eq!(schema(&seeded).await, expected);
        assert_eq!(metadata(&seeded).await, metadata(&migrated).await);
    }

    #[tokio::test]
    async fn seeded_stores_do_not_share_writes() {
        let first_dir = tempfile::tempdir().unwrap();
        let first = RuntimeStore::open(first_dir.path()).await.unwrap();
        first.set_metadata("template.test", "first").await.unwrap();

        let second_dir = tempfile::tempdir().unwrap();
        let second = RuntimeStore::open(second_dir.path()).await.unwrap();

        assert_eq!(second.get_metadata("template.test").await.unwrap(), None);
    }

    #[tokio::test]
    async fn an_existing_database_is_never_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join(RUNTIME_DATABASE_FILE_NAME);
        std::fs::write(&path, b"").unwrap();

        assert!(!seed_new_store(&path).await.unwrap());
        assert!(std::fs::read(&path).unwrap().is_empty());
    }
}
