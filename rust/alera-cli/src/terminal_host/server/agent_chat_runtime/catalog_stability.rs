//! A catalog refresh that does not flap, as T3 Code 9bcca0443c and
//! d47f2e03ff: one failed check of a ready provider keeps it ready until the
//! next check also fails, and models it discovered stay when discovery
//! fails. A definite answer (turned off, setup needed, not installed, signed
//! out) always applies at once.

use std::collections::HashMap;

use serde_json::Value;

/// `next` with the last known good state of each provider whose check
/// failed for no definite reason. `failures` counts each instance's
/// consecutive transient failures.
pub(super) fn stabilize(
    previous: Option<&Value>,
    next: Vec<Value>,
    failures: &mut HashMap<String, u32>,
) -> Vec<Value> {
    let previous: HashMap<&str, &Value> = previous
        .and_then(|value| value["providers"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|entry| Some((entry["providerInstanceId"].as_str()?, entry)))
        .collect();
    next.into_iter()
        .map(|mut entry| {
            let Some(id) = entry["providerInstanceId"].as_str().map(str::to_owned) else {
                return entry;
            };
            let before = previous.get(id.as_str()).copied();
            if entry["available"] == Value::Bool(true) || definite(&entry) {
                failures.remove(&id);
            } else if let Some(before) = before.filter(|before| before["available"] == true) {
                let count = failures.entry(id.clone()).or_default();
                *count += 1;
                if *count == 1 {
                    entry = kept_ready(before, &entry);
                }
            }
            if let Some(before) = previous.get(id.as_str()) {
                keep_discovered_models(before, &mut entry);
            }
            entry
        })
        .collect()
}

fn definite(entry: &Value) -> bool {
    entry["enabled"] == false
        || entry["setupRequired"] == true
        || entry["installed"] == false
        || entry["auth"]["status"] == "signedOut"
}

/// The earlier ready entry, stamped with this check's time.
fn kept_ready(before: &Value, next: &Value) -> Value {
    let mut kept = before.clone();
    kept["checkedAt"] = next["checkedAt"].clone();
    kept
}

/// Discovered models outlive a failed discovery; its error stays visible.
fn keep_discovered_models(before: &Value, entry: &mut Value) {
    let discovered = |entry: &Value| {
        entry["modelsSource"]
            .as_str()
            .is_some_and(|s| s.starts_with("discovered"))
    };
    if entry["modelsError"].is_string() && !discovered(entry) && discovered(before) {
        entry["models"] = before["models"].clone();
        entry["modelsSource"] = before["modelsSource"].clone();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn entry(available: bool, extra: Value) -> Value {
        let mut entry = json!({
            "providerInstanceId": "codex", "enabled": true, "available": available,
            "setupRequired": false, "installed": true, "auth": {"status": "signedIn"},
            "checkedAt": "t", "models": [], "modelsSource": "providerDefault",
        });
        for (key, value) in extra.as_object().unwrap() {
            entry[key] = value.clone();
        }
        entry
    }

    fn catalog(entry: Value) -> Value {
        json!({"providers": [entry]})
    }

    #[test]
    fn one_failed_check_keeps_a_ready_provider_ready() {
        let mut failures = HashMap::new();
        let ready = catalog(entry(true, json!({"version": "1"})));
        let failed = entry(
            false,
            json!({"unavailableReason": "Agent status check timed out.", "checkedAt": "t2"}),
        );
        let first = stabilize(Some(&ready), vec![failed.clone()], &mut failures);
        assert_eq!(first[0]["available"], true);
        assert_eq!(first[0]["checkedAt"], "t2");
        let second = stabilize(
            Some(&catalog(first[0].clone())),
            vec![failed],
            &mut failures,
        );
        assert_eq!(second[0]["available"], false);
    }

    #[test]
    fn a_definite_answer_applies_at_once() {
        let mut failures = HashMap::new();
        let ready = catalog(entry(true, json!({})));
        let signed_out = entry(false, json!({"auth": {"status": "signedOut"}}));
        let next = stabilize(Some(&ready), vec![signed_out], &mut failures);
        assert_eq!(next[0]["available"], false);
    }

    #[test]
    fn discovered_models_outlive_a_failed_discovery() {
        let mut failures = HashMap::new();
        let ready = catalog(entry(
            true,
            json!({"models": [{"id": "gpt"}], "modelsSource": "discovered"}),
        ));
        let failed = entry(
            true,
            json!({"modelsError": "Model discovery timed out.", "models": [{"id": null}]}),
        );
        let next = stabilize(Some(&ready), vec![failed], &mut failures);
        assert_eq!(next[0]["models"], json!([{"id": "gpt"}]));
        assert_eq!(next[0]["modelsSource"], "discovered");
        assert_eq!(next[0]["modelsError"], "Model discovery timed out.");
    }
}
