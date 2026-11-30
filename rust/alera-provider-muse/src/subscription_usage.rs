//! Muse's account-wide subscription usage. `usage/changed` carries no session
//! id and is no event of the chat: the adapter hands each report to the
//! configured sink, which keeps it for Limits.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;

/// One `usage/changed` report: the session window, the weekly window and the
/// subscription tier. Percentages are Muse's own and may exceed 100.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseSubscriptionUsage {
    pub observed_at_ms: i64,
    #[serde(default)]
    pub tier: String,
    pub window: MuseUsageWindow,
    pub weekly: MuseUsageWindow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MuseUsageWindow {
    pub used_percent: f64,
    pub resets_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_duration_mins: Option<f64>,
}

/// Receives every usage report, whichever session's host sent it.
pub type MuseUsageSink = Arc<dyn Fn(MuseSubscriptionUsage) + Send + Sync>;

pub(crate) const USAGE_CHANGED: &str = "usage/changed";

/// The report in `usage/changed` params, or `None` when they do not parse.
pub(crate) fn parse_usage(params: &Value) -> Option<MuseSubscriptionUsage> {
    let usage: MuseSubscriptionUsage = serde_json::from_value(params.clone()).ok()?;
    let valid = |window: &MuseUsageWindow| {
        window.used_percent.is_finite() && window.used_percent >= 0.0 && window.resets_at_ms > 0
    };
    (usage.observed_at_ms > 0 && valid(&usage.window) && valid(&usage.weekly)).then_some(usage)
}

impl crate::MuseProvider {
    /// Hands a `usage/changed` frame to the usage sink. `true` when the
    /// frame was one, so it yields no event.
    pub(crate) fn take_usage_report(&self, frame: &muse_agent_sdk::MuseFrame) -> bool {
        if frame.method() != Some(USAGE_CHANGED) {
            return false;
        }
        if let (Some(sink), Some(usage)) = (
            self.config.usage_sink.as_ref(),
            frame.params().and_then(parse_usage),
        ) {
            sink(usage);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_report_parses_and_a_malformed_one_does_not() {
        let usage = parse_usage(&json!({
            "observedAtMs": 1_764_000_000_000_i64,
            "tier": "Pro",
            "window": {"usedPercent": 42.5, "windowDurationMins": 300, "resetsAtMs": 1_764_010_000_000_i64},
            "weekly": {"usedPercent": 130, "resetsAtMs": 1_764_500_000_000_i64}
        }))
        .unwrap();
        assert_eq!(usage.tier, "Pro");
        assert_eq!(usage.window.window_duration_mins, Some(300.0));
        assert_eq!(usage.weekly.used_percent, 130.0);
        assert!(parse_usage(&json!({"tier": "Pro"})).is_none());
        assert!(parse_usage(&json!({
            "observedAtMs": 1,
            "window": {"usedPercent": -1, "resetsAtMs": 1},
            "weekly": {"usedPercent": 1, "resetsAtMs": 1}
        }))
        .is_none());
    }
}
