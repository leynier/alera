use alera_provider_muse::{MuseSubscriptionUsage, MuseUsageWindow};

use super::{muse_snapshot, read_muse_usage_at, record_muse_usage_at};

fn usage(observed_at_ms: i64, tier: &str, session_percent: f64) -> MuseSubscriptionUsage {
    MuseSubscriptionUsage {
        observed_at_ms,
        tier: tier.into(),
        window: MuseUsageWindow {
            used_percent: session_percent,
            resets_at_ms: observed_at_ms + 3_600_000,
            window_duration_mins: Some(300.0),
        },
        weekly: MuseUsageWindow {
            used_percent: 130.0,
            resets_at_ms: observed_at_ms + 86_400_000,
            window_duration_mins: None,
        },
    }
}

#[test]
fn the_newest_report_is_kept_and_a_late_older_one_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("runtime").join("muse-usage.json");
    assert!(read_muse_usage_at(&path).is_none());
    record_muse_usage_at(&path, &usage(2_000, "Pro", 40.0));
    record_muse_usage_at(&path, &usage(1_000, "Free", 90.0));
    assert_eq!(read_muse_usage_at(&path), Some(usage(2_000, "Pro", 40.0)));
    record_muse_usage_at(&path, &usage(3_000, "Pro", 55.0));
    assert_eq!(read_muse_usage_at(&path).unwrap().window.used_percent, 55.0);
}

#[test]
fn a_report_becomes_session_and_weekly_windows_named_by_tier() {
    let snapshot =
        serde_json::to_value(muse_snapshot(&usage(1_764_000_000_000, " Pro ", 40.0))).unwrap();
    assert_eq!(snapshot["provider"], "muse");
    assert_eq!(snapshot["status"], "ok");
    assert_eq!(snapshot["displayName"], "Pro");
    assert_eq!(snapshot["updatedAt"], 1_764_000_000_000_i64);
    assert_eq!(snapshot["windows"][0]["label"], "Session");
    assert_eq!(snapshot["windows"][0]["windowMinutes"], 300);
    assert_eq!(snapshot["windows"][0]["usedPercent"], 40.0);
    assert_eq!(snapshot["windows"][0]["resetsAt"], 1_764_003_600_000_i64);
    assert_eq!(snapshot["windows"][1]["label"], "Weekly");
    assert_eq!(snapshot["windows"][1]["windowMinutes"], 10_080);
    assert_eq!(snapshot["windows"][1]["usedPercent"], 100.0);
    let untiered = serde_json::to_value(muse_snapshot(&usage(1, "", 0.0))).unwrap();
    assert_eq!(untiered["displayName"], "Muse Code");
}
