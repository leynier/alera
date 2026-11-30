mod support;

use std::sync::{Arc, Mutex};

use alera_provider_muse::{MuseProvider, MuseProviderConfig, MuseSubscriptionUsage};
use alera_provider_protocol::{EventKind, Provider, SessionStartInput};
use serde_json::json;
use support::{initialize_response, session_response, ScriptedTransport};

#[tokio::test]
async fn usage_reports_reach_the_sink_and_never_the_chat() {
    let reports: Arc<Mutex<Vec<MuseSubscriptionUsage>>> = Arc::default();
    let seen = reports.clone();
    let config = MuseProviderConfig {
        usage_sink: Some(Arc::new(move |usage| seen.lock().unwrap().push(usage))),
        ..MuseProviderConfig::default()
    };
    let script = vec![
        initialize_response(),
        session_response(2, "muse-session"),
        json!({"jsonrpc": "2.0", "method": "usage/changed", "params": {
            "observedAtMs": 1_764_000_000_000_i64,
            "tier": "Pro",
            "window": {"usedPercent": 40, "windowDurationMins": 300, "resetsAtMs": 1_764_010_000_000_i64},
            "weekly": {"usedPercent": 12, "resetsAtMs": 1_764_500_000_000_i64}
        }}),
        json!({"jsonrpc": "2.0", "method": "usage/changed", "params": {"broken": true}}),
        json!({"jsonrpc": "2.0", "method": "turn/started",
            "params": {"sessionId": "muse-session", "turnId": "turn-1"}}),
    ];
    let mut provider =
        MuseProvider::with_transport(ScriptedTransport::new(script), config).unwrap();
    provider.initialize().await.unwrap();
    provider
        .start_session(SessionStartInput::new("app-thread"))
        .await
        .unwrap();
    for kind in [
        EventKind::SessionStarted,
        EventKind::ThreadStarted,
        EventKind::TurnStarted,
    ] {
        assert_eq!(provider.next_event().await.unwrap().unwrap().kind, kind);
    }
    let reports = reports.lock().unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].tier, "Pro");
    assert_eq!(reports[0].window.used_percent, 40.0);
    assert_eq!(reports[0].weekly.resets_at_ms, 1_764_500_000_000);
}
