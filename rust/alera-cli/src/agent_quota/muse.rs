// Muse Code limits. Only a running `muse serve` reports usage, in
// account-wide `usage/changed` notifications, so no probe can fetch it: the
// Muse adapter's reports are kept in the runtime directory, where the host's
// quota fetch and an SSH runtime proxy both read the newest one.

const MUSE_USAGE_FILE: &str = "muse-usage.json";
const MUSE_DISPLAY_NAME: &str = "Muse Code";

static MUSE_USAGE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn muse_usage_path() -> PathBuf {
    crate::runtime_dir(&crate::cli::RuntimeDirArgs { runtime_dir: None }).join(MUSE_USAGE_FILE)
}

/// Keeps `usage` as Muse's latest report, unless a newer one is kept.
pub(crate) fn record_muse_usage(usage: &alera_provider_muse::MuseSubscriptionUsage) {
    record_muse_usage_at(&muse_usage_path(), usage);
}

fn record_muse_usage_at(path: &std::path::Path, usage: &alera_provider_muse::MuseSubscriptionUsage) {
    let _guard = MUSE_USAGE_WRITE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if read_muse_usage_at(path).is_some_and(|kept| kept.observed_at_ms > usage.observed_at_ms) {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(usage) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Another process may read it at any time, so it is replaced whole.
    let staged = path.with_extension(format!("json.{}.tmp", std::process::id()));
    if std::fs::write(&staged, bytes).is_err() || std::fs::rename(&staged, path).is_err() {
        let _ = std::fs::remove_file(&staged);
    }
}

fn read_muse_usage_at(path: &std::path::Path) -> Option<alera_provider_muse::MuseSubscriptionUsage> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

async fn fetch_muse() -> QuotaSnapshot {
    let path = muse_usage_path();
    let kept = tokio::task::spawn_blocking(move || read_muse_usage_at(&path))
        .await
        .ok()
        .flatten();
    match kept {
        Some(usage) => muse_snapshot(&usage),
        None => QuotaSnapshot::unavailable(
            "muse",
            "default",
            MUSE_DISPLAY_NAME,
            "Muse Code reports its limits while a Muse session runs",
        ),
    }
}

/// The session and weekly windows, with the tier as the display name. The
/// snapshot is as old as the report, so an old one reads as stale.
fn muse_snapshot(usage: &alera_provider_muse::MuseSubscriptionUsage) -> QuotaSnapshot {
    let window = |label: &str, window: &alera_provider_muse::MuseUsageWindow, minutes: i64| {
        QuotaWindow {
            label: label.to_string(),
            used_percent: window.used_percent.clamp(0.0, 100.0),
            window_minutes: Some(minutes),
            resets_at: Some(window.resets_at_ms),
            reset_description: None,
        }
    };
    let session_minutes = usage
        .window
        .window_duration_mins
        .map(|minutes| minutes.round() as i64)
        .filter(|minutes| *minutes > 0)
        .unwrap_or(SESSION_WINDOW_MINUTES);
    let tier = usage.tier.trim();
    let mut snapshot = QuotaSnapshot::ok(
        "muse",
        "default",
        if tier.is_empty() { MUSE_DISPLAY_NAME } else { tier },
        vec![
            window("Session", &usage.window, session_minutes),
            window("Weekly", &usage.weekly, WEEKLY_WINDOW_MINUTES),
        ],
        Vec::new(),
    );
    snapshot.updated_at = usage.observed_at_ms;
    snapshot
}
