//! Removes the files a model probe's session leaves in the Antigravity
//! profile, after T3 Code's `removeAntigravitySessionFiles`.

use crate::{antigravity_user_home, AntigravityProviderConfig, GEMINI_HOME_ENV};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The profile root the runtime keeps sessions under: the configured profile
/// directory, else `GEMINI_HOME`, else `~/.gemini`.
pub fn profile_root(config: &AntigravityProviderConfig) -> Option<PathBuf> {
    if let Some(profile) = &config.profile_dir {
        return Some(profile.clone());
    }
    let gemini_home = config
        .env
        .get(OsStr::new(GEMINI_HOME_ENV))
        .cloned()
        .or_else(|| std::env::var_os(GEMINI_HOME_ENV))
        .filter(|value| !value.is_empty());
    if let Some(home) = gemini_home {
        return Some(PathBuf::from(home));
    }
    antigravity_user_home(config).map(|home| home.join(".gemini"))
}

fn is_uuid_v4(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            14 => *byte == b'4',
            _ => byte.is_ascii_hexdigit(),
        })
}

/// Removes session `id`'s conversation files and brain directory, only when
/// the session provably ran in `cwd`, the probe's private working directory:
/// its 1.4 `.meta` records it, or on 1.5, which writes no `.meta`, every
/// workspace its database records is `cwd`.
pub async fn remove_session_files(root: &Path, id: &str, cwd: &Path) {
    if !is_uuid_v4(id) {
        return;
    }
    let acp = root.join("antigravity-acp");
    let base = acp.join("conversations").join(id);
    let meta = base.with_extension("meta");
    let owned = match std::fs::read_to_string(&meta) {
        Ok(text) => {
            serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|meta| {
                    meta.get("cwd")
                        .and_then(|cwd| cwd.as_str())
                        .map(PathBuf::from)
                })
                .as_deref()
                == Some(cwd)
        }
        Err(_) => crate::session_db::workspace_paths(root, id)
            .await
            .is_some_and(|paths| paths.iter().all(|path| same_path(path, cwd))),
    };
    if !owned {
        return;
    }
    for suffix in ["db", "db-wal", "db-shm", "db-journal", "meta"] {
        let _ = std::fs::remove_file(base.with_extension(suffix));
    }
    let _ = std::fs::remove_dir_all(acp.join("brain").join(id));
    let _ = std::fs::remove_file(acp.join("annotations").join(format!("{id}.pbtxt")));
}

/// The runtime may record the resolved path (macOS `/var` is `/private/var`).
fn same_path(left: &Path, right: &Path) -> bool {
    let resolve = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    resolve(left) == resolve(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SESSION: &str = "0f8fad5b-d9cb-469f-a165-70867728950e";

    #[tokio::test]
    async fn a_1_5_probe_session_is_removed_when_its_database_names_the_probe_folder() {
        let root = tempfile::tempdir().unwrap();
        let probe = tempfile::tempdir().unwrap();
        let acp = root.path().join("antigravity-acp");
        std::fs::create_dir_all(acp.join("conversations")).unwrap();
        std::fs::create_dir_all(acp.join("brain").join(SESSION)).unwrap();
        let db = acp.join("conversations").join(format!("{SESSION}.db"));
        crate::session_db::testkit::write_session_db(&db, SESSION, probe.path().to_str().unwrap())
            .await;
        remove_session_files(root.path(), SESSION, Path::new("/tmp/elsewhere")).await;
        assert!(db.exists());
        remove_session_files(root.path(), SESSION, probe.path()).await;
        assert!(!db.exists());
        assert!(!acp.join("brain").join(SESSION).exists());
    }
}
