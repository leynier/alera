//! What a chat's pull request watch tells the chat
//! (`chatOrchestrationPullRequestsV1`), ported from T3 Code's watch notices.
//! A pure step over the watch state and one review snapshot; the check part
//! is `chat_pull_request_checks.rs`, the comment part
//! `chat_pull_request_remarks.rs`.

use serde_json::{json, Value};

use super::chat_pull_request_checks::{checks_step, ChecksRead};
use super::chat_pull_request_remarks::{comment_id, comments, fresh_remarks, seen_comments};

/// Comment-only notices in a row before the watch stops.
pub(crate) const COMMENT_ONLY_LIMIT: u64 = 10;
/// Failed reads in a row before the watch stops.
pub(crate) const READ_FAILURE_LIMIT: u64 = 8;

pub(crate) const WATCHING_FOOTER: &str = "Look into each item and act on it as your task requires. This PR stays linked and watched, so do not link, watch, or list it again. End your turn when you are done, and Alera wakes you on the next change. When you hand the work back to the user, call unwatch_pull_request first so the chat returns to their inbox.";
const WATCHING_FOOTER_PLURAL: &str = "Look into each item and act on it as your task requires. Each PR Alera still watches stays linked and watched, so do not link, watch, or list them again. End your turn when you are done, and Alera wakes you on the next change. When you hand the work back to the user, call unwatch_pull_request for each first so the chat returns to their inbox.";

/// Why a read of the watched review failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ReadFailure {
    /// The host limited the rate; the watch waits for the next tick.
    RateLimited,
    /// The host command or network failed; such failures can outlast the
    /// failure limit, so the watch stays for recovery.
    Transient,
    /// This computer cannot use the host (CLI missing, signed out); the
    /// reason is the host's own setup instruction.
    Unusable(String),
    /// The pull request could not be found as this watch's.
    Missing,
}

#[derive(Debug, PartialEq)]
pub(crate) struct WatchStep {
    pub state: Value,
    pub notice: Option<String>,
    /// The watch ends after this step.
    pub stop: bool,
}

/// The state a new watch starts from. A read at the start is its baseline:
/// the comments, checks and conflict already there never wake the chat.
/// Watching again keeps the earlier check and conflict state.
pub(crate) fn start_state(
    previous: Option<&Value>,
    snapshot: Option<&Value>,
    now_ms: i64,
) -> Value {
    let mut state = previous.cloned().unwrap_or_else(|| json!({}));
    if !state.is_object() {
        state = json!({});
    }
    state["commentStreak"] = json!(0);
    state["readFailures"] = json!(0);
    state["primed"] = json!(false);
    match snapshot.map(|snapshot| &snapshot["review"]) {
        Some(review) if review.is_object() => {
            let mut seen = seen_comments(&state);
            seen.extend(comments(review).iter().map(|comment| comment_id(comment)));
            state["seenComments"] = json!(seen);
            prime(&mut state, review, "", now_ms);
        }
        _ => state["seenComments"] = json!(seen_comments(&state)),
    }
    state
}

/// Records `review` as the watch's baseline.
fn prime(state: &mut Value, review: &Value, provider: &str, now_ms: i64) {
    let head = review["headSha"].as_str().filter(|sha| !sha.is_empty());
    if head.is_some() {
        state["headSha"] = json!(head);
    }
    checks_step(
        state,
        &ChecksRead {
            review,
            provider,
            head_moved: false,
            baseline: true,
            commit: "",
            now_ms,
        },
    );
    state["conflictNotified"] = json!(review["mergeable"] == "CONFLICTING");
    state["primed"] = json!(true);
}

fn give_up(number: i64, url: &str, failure: &ReadFailure) -> String {
    match failure {
        ReadFailure::Unusable(reason) => format!(
            "Alera stopped watching pull request #{number} ({url}) because this computer cannot use the host: {} Fix that, then call watch_pull_request only if it is still open.",
            reason.trim()
        ),
        _ => format!(
            "Alera stopped watching pull request #{number} ({url}) because it failed to read it from the host {READ_FAILURE_LIMIT} times in a row. Check it yourself, and call watch_pull_request only if it is still open."
        ),
    }
}

/// One read of the watched review, `now_ms` being the read's time.
pub(crate) fn step(
    number: i64,
    url: &str,
    state: &Value,
    read: Result<&Value, ReadFailure>,
    now_ms: i64,
) -> WatchStep {
    let mut state = state.clone();
    let read = match read {
        Ok(snapshot) if snapshot["authStatus"] != "authenticated" => {
            Err(ReadFailure::Unusable(unusable_reason(snapshot)))
        }
        Ok(snapshot) if !snapshot["review"].is_object() => Err(ReadFailure::Missing),
        other => other,
    };
    let snapshot = match read {
        Ok(snapshot) => snapshot,
        Err(ReadFailure::RateLimited | ReadFailure::Transient) => {
            return WatchStep {
                state,
                notice: None,
                stop: false,
            }
        }
        Err(failure) => {
            let failures = state["readFailures"].as_u64().unwrap_or(0) + 1;
            state["readFailures"] = json!(failures);
            let stop = failures >= READ_FAILURE_LIMIT;
            return WatchStep {
                notice: stop.then(|| give_up(number, url, &failure)),
                state,
                stop,
            };
        }
    };
    let review = &snapshot["review"];
    state["readFailures"] = json!(0);
    match review["state"].as_str() {
        Some("MERGED") => {
            let base = review["baseRefName"]
                .as_str()
                .filter(|base| !base.is_empty())
                .unwrap_or("its base branch");
            return WatchStep {
                state,
                notice: Some(format!(
                    "Pull request #{number} ({url}) was merged into {base}, so Alera stopped watching it."
                )),
                stop: true,
            };
        }
        Some("CLOSED") => {
            return WatchStep {
                state,
                notice: Some(format!(
                    "Pull request #{number} ({url}) was closed without merging, so Alera stopped watching it. If it is reopened, call watch_pull_request to watch it again."
                )),
                stop: true,
            }
        }
        _ => {}
    }
    let provider = snapshot["provider"].as_str().unwrap_or("");
    // A watch that could not read at its start learns everything already there.
    if state["primed"] != true {
        let seen: Vec<String> = comments(review).iter().map(|c| comment_id(c)).collect();
        state["seenComments"] = json!(seen);
        prime(&mut state, review, provider, now_ms);
        return WatchStep {
            state,
            notice: None,
            stop: false,
        };
    }
    let head = review["headSha"].as_str().filter(|sha| !sha.is_empty());
    let head_moved = head.is_some() && state["headSha"].as_str() != head;
    if head_moved {
        state["headSha"] = json!(head);
    }
    let commit = state["headSha"]
        .as_str()
        .map(|sha| format!(" on {}", &sha[..sha.len().min(7)]))
        .unwrap_or_default();
    let mut blocks = checks_step(
        &mut state,
        &ChecksRead {
            review,
            provider,
            head_moved,
            baseline: false,
            commit: &commit,
            now_ms,
        },
    );
    let other_news = head_moved || !blocks.is_empty();

    if let Some(remarks) = fresh_remarks(&mut state, review) {
        blocks.push(remarks);
    }

    // Like a failed check, a conflict a push did not resolve is news again.
    let told = !head_moved && state["conflictNotified"] == true;
    let conflicting = review["mergeable"] == "CONFLICTING";
    let mut conflict_news = false;
    if conflicting && !told {
        let base = review["baseRefName"].as_str().unwrap_or("the base branch");
        blocks.push(format!("- The branch now conflicts with {base}."));
        conflict_news = true;
    }
    // "UNKNOWN" is a host still computing after a push; only an answer clears it.
    let unknown = review["mergeable"] == "UNKNOWN" || review["mergeable"].is_null();
    state["conflictNotified"] = json!(if unknown { told } else { conflicting });

    if blocks.is_empty() {
        if other_news {
            state["commentStreak"] = json!(0);
        }
        return WatchStep {
            state,
            notice: None,
            stop: false,
        };
    }
    let streak = if other_news || conflict_news {
        0
    } else {
        state["commentStreak"].as_u64().unwrap_or(0) + 1
    };
    state["commentStreak"] = json!(streak);
    let stop = streak >= COMMENT_ONLY_LIMIT;
    let footer = if stop {
        format!("Alera stopped watching after {COMMENT_ONLY_LIMIT} comment-only updates in a row. Call watch_pull_request to watch it again.")
    } else {
        WATCHING_FOOTER.to_owned()
    };
    WatchStep {
        state,
        notice: Some(format!(
            "Update on pull request #{number} ({url}), which Alera is watching for you:\n{}\n\n{footer}",
            blocks.join("\n")
        )),
        stop,
    }
}

/// The host's own setup instruction for a snapshot it could not authenticate.
fn unusable_reason(snapshot: &Value) -> String {
    if let Some(reason) = snapshot["unavailableReason"]
        .as_str()
        .filter(|reason| !reason.trim().is_empty())
    {
        return reason.to_owned();
    }
    match snapshot["authStatus"].as_str() {
        Some("cliMissing") => "the host's CLI is not installed.".to_owned(),
        Some("notAuthenticated" | "unauthenticated") => {
            "the host's CLI is not signed in.".to_owned()
        }
        _ => "the workspace has no remote Alera can read pull requests from.".to_owned(),
    }
}

/// One wake for news on several pull requests of a chat, with the closing
/// instructions said once.
pub(crate) fn combine_notices(notices: &[String]) -> String {
    if notices.len() == 1 {
        return notices[0].clone();
    }
    let closing = format!("\n\n{WATCHING_FOOTER}");
    let watching = notices.iter().any(|notice| notice.ends_with(&closing));
    let mut parts: Vec<&str> = notices
        .iter()
        .map(|notice| notice.strip_suffix(closing.as_str()).unwrap_or(notice))
        .collect();
    if watching {
        parts.push(WATCHING_FOOTER_PLURAL);
    }
    parts.join("\n\n")
}
