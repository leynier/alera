//! The check part of a chat pull request watch step, ported from T3 Code's
//! `evaluatePullRequestWatch`: failures are told per newly failed check, a
//! failure seen while other checks run (or a rerun of a failed one) owes one
//! wake once every check has finished, new passing checks wake again, and a
//! GitHub head that reports no checks for 15 minutes wakes once.

use serde_json::{json, Value};

use super::pull_request_watch_evaluation::{check_failed, check_passed};

/// How long a head may go without any check before the chat is told.
pub(crate) const NO_CHECKS_MS: i64 = 15 * 60_000;
const LIST_LIMIT: usize = 10;

/// What one read said about the checks.
pub(crate) struct ChecksRead<'a> {
    pub review: &'a Value,
    /// `snapshot.provider`; only GitHub always reports checks.
    pub provider: &'a str,
    pub head_moved: bool,
    /// The first read of a watch records the state without telling it.
    pub baseline: bool,
    pub commit: &'a str,
    pub now_ms: i64,
}

fn names(state: &Value, key: &str) -> Vec<String> {
    state[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|name| name.as_str().map(str::to_owned))
        .collect()
}

fn name(check: &Value) -> String {
    check["name"].as_str().unwrap_or("check").to_owned()
}

fn failed_line(check: &Value) -> String {
    let bucket = check["bucket"].as_str().unwrap_or("");
    let status = if matches!(bucket, "fail" | "failure" | "") {
        String::new()
    } else {
        format!(" ({bucket})")
    };
    let link = check["url"]
        .as_str()
        .filter(|url| !url.is_empty())
        .map(|url| format!(" {url}"))
        .unwrap_or_default();
    format!("  - {}{status}{link}", name(check))
}

pub(crate) fn list(lines: Vec<String>) -> String {
    let more = lines.len().saturating_sub(LIST_LIMIT);
    let mut shown: Vec<String> = lines.into_iter().take(LIST_LIMIT).collect();
    if more > 0 {
        shown.push(format!("  - and {more} more"));
    }
    shown.join("\n")
}

/// Updates the check fields of `state` and returns the news blocks.
pub(crate) fn checks_step(state: &mut Value, read: &ChecksRead<'_>) -> Vec<String> {
    let commit = read.commit;
    let moved = read.head_moved;
    let failed_before = if moved {
        Vec::new()
    } else {
        names(state, "failedChecks")
    };
    let was_passed = !moved && state["checksPassed"] == true;
    let passed_before = if moved {
        Vec::new()
    } else {
        names(state, "passedChecks")
    };
    let owed_before = !moved && state["checksOwed"] == true;
    let checks = read.review["checks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut blocks = Vec::new();

    if checks.is_empty() {
        // Hosts return no checks when the read fails, so the last state stays.
        state["failedChecks"] = json!(failed_before);
        state["checksPassed"] = json!(was_passed);
        state["passedChecks"] = json!(passed_before);
        state["checksOwed"] = json!(owed_before);
        let since = if moved || read.baseline {
            Some(read.now_ms)
        } else {
            state["checksAwaitedSince"].as_i64()
        };
        let mut awaited = since;
        if let Some(since) = since {
            let waited = read.now_ms - since;
            if waited >= NO_CHECKS_MS {
                if read.provider == "github" {
                    let minutes = (waited as f64 / 60_000.0).round() as i64;
                    blocks.push(format!("- No checks have reported{commit} after {minutes} minutes. None may be configured to run on this change."));
                }
                awaited = None;
            }
        }
        state["checksAwaitedSince"] = json!(awaited);
        return blocks;
    }
    state["checksAwaitedSince"] = Value::Null;

    let failed: Vec<&Value> = checks.iter().filter(|check| check_failed(check)).collect();
    let failed_names: Vec<String> = failed.iter().map(|check| name(check)).collect();
    let running = checks
        .iter()
        .any(|check| !check_failed(check) && !check_passed(check));
    let newly: Vec<&Value> = failed
        .iter()
        .copied()
        .filter(|check| !failed_before.contains(&name(check)))
        .collect();
    if !newly.is_empty() && !read.baseline {
        let lines = newly.iter().map(|check| failed_line(check)).collect();
        blocks.push(format!("- Checks failed{commit}:\n{}", list(lines)));
    }

    let passed_now = !running && failed.is_empty();
    let gate: Vec<String> = checks.iter().map(name).collect();
    let told = if was_passed && passed_before.is_empty() {
        gate.clone()
    } else {
        passed_before
    };
    // Checks can start and finish between reads; a new passing name is news.
    let grew = gate.iter().any(|name| !told.contains(name));
    let mut owed = false;
    if passed_now && (!was_passed || grew) {
        if !read.baseline {
            let count = gate.len();
            let noun = if count == 1 { "check" } else { "checks" };
            blocks.push(format!("- All {count} {noun} passed{commit}."));
        }
    } else if !failed.is_empty() {
        let rerun = failed_before
            .iter()
            .any(|name| !failed_names.contains(name));
        if running {
            owed = owed_before || rerun || !newly.is_empty();
        } else if (owed_before || rerun) && !read.baseline {
            let passing = checks.iter().filter(|check| check_passed(check)).count();
            let lines = failed.iter().map(|check| failed_line(check)).collect();
            blocks.push(format!(
                "- Every check has finished{commit}: {passing} passed, {} still failing:\n{}",
                failed.len(),
                list(lines)
            ));
        }
    }
    state["failedChecks"] = json!(failed_names);
    state["checksPassed"] = json!(passed_now);
    let mut passed_names = Vec::new();
    if passed_now {
        passed_names = told;
        for name in gate {
            if !passed_names.contains(&name) {
                passed_names.push(name);
            }
        }
    }
    state["passedChecks"] = json!(passed_names);
    state["checksOwed"] = json!(owed);
    state["checksPending"] = json!(running);
    blocks
}

/// What the checks look like right now, as `watch_pull_request` reports it.
pub(crate) fn checks_state(review: &Value) -> &'static str {
    let checks = review["checks"].as_array().cloned().unwrap_or_default();
    if checks.is_empty() {
        "none"
    } else if checks.iter().any(check_failed) {
        "failed"
    } else if checks.iter().all(check_passed) {
        "passed"
    } else {
        "pending"
    }
}
