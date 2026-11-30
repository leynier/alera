use serde_json::{json, Value};

use super::chat_pull_request_checks::NO_CHECKS_MS;
use super::chat_pull_request_notices::{
    combine_notices, start_state, step, ReadFailure, WatchStep, COMMENT_ONLY_LIMIT,
    READ_FAILURE_LIMIT, WATCHING_FOOTER,
};

const URL: &str = "https://github.com/acme/app/pull/7";
const NOW: i64 = 1_800_000_000_000;

fn snapshot(review: Value) -> Value {
    let mut base = json!({"number": 7, "state": "OPEN", "headSha": "abcdef123", "author": "owner",
        "baseRefName": "main", "mergeable": "MERGEABLE", "checks": [], "comments": []});
    for (key, value) in review.as_object().unwrap() {
        base[key] = value.clone();
    }
    json!({"authStatus": "authenticated", "provider": "github", "review": base})
}

fn comment(id: i64, author: &str, body: &str) -> Value {
    json!({"id": id, "author": author, "body": body, "path": "src/lib.rs", "url": format!("{URL}#c{id}")})
}

fn check(name: &str, bucket: &str) -> Value {
    json!({"name": name, "bucket": bucket, "url": ""})
}

fn run(state: &Value, review: Value) -> WatchStep {
    step(7, URL, state, Ok(&snapshot(review)), NOW)
}

fn primed() -> Value {
    run(&start_state(None, None, NOW), json!({})).state
}

#[test]
fn existing_comments_never_wake_and_new_ones_use_the_t3_notice() {
    let state = start_state(None, None, NOW);
    let primed = run(&state, json!({"comments": [comment(1, "rev", "old")]}));
    assert_eq!(primed.notice, None);
    let woke = run(
        &primed.state,
        json!({"comments": [comment(1, "rev", "old"),
        comment(2, "rev", "Please <!-- hidden --> rename\n  this."), comment(3, "owner", "mine")]}),
    );
    assert_eq!(
        woke.notice.as_deref().unwrap(),
        format!("Update on pull request #7 (https://github.com/acme/app/pull/7), which Alera is watching for you:\n- 1 new comment:\n  - rev on src/lib.rs: \"Please rename this.\" https://github.com/acme/app/pull/7#c2\n\n{WATCHING_FOOTER}")
    );
    assert!(!woke.stop);
}

#[test]
fn checks_and_conflicts_are_told_once_per_head() {
    let state = primed();
    let failed = json!({"checks": [{"name": "test", "bucket": "fail", "url": "https://ci/1"},
        {"name": "lint", "bucket": "cancel", "url": ""}], "mergeable": "CONFLICTING"});
    let woke = run(&state, failed.clone());
    let notice = woke.notice.unwrap();
    assert!(
        notice.contains("- Checks failed on abcdef1:\n  - test https://ci/1\n  - lint (cancel)")
    );
    assert!(notice.contains("- The branch now conflicts with main."));
    assert_eq!(run(&woke.state, failed).notice, None);
    let pushed = json!({"headSha": "9999999aaa", "checks": [check("test", "pass")]});
    let green = run(&woke.state, pushed);
    assert!(green
        .notice
        .unwrap()
        .contains("- All 1 check passed on 9999999."));
}

#[test]
fn a_push_that_still_conflicts_wakes_again_and_unknown_keeps_the_conflict() {
    let woke = run(&primed(), json!({"mergeable": "CONFLICTING"}));
    assert!(woke.notice.is_some());
    let computing = run(&woke.state, json!({"mergeable": "UNKNOWN"}));
    assert_eq!(computing.notice, None);
    assert_eq!(computing.state["conflictNotified"], true);
    let pushed = run(
        &computing.state,
        json!({"headSha": "1234567bbb", "mergeable": "CONFLICTING"}),
    );
    assert!(pushed
        .notice
        .unwrap()
        .contains("- The branch now conflicts with main."));
}

#[test]
fn a_failure_while_checks_run_wakes_again_once_every_check_finished() {
    let running = run(
        &primed(),
        json!({"checks": [check("test", "fail"), check("lint", "pending")]}),
    );
    assert!(running
        .notice
        .unwrap()
        .contains("- Checks failed on abcdef1:"));
    let finished = run(
        &running.state,
        json!({"checks": [check("test", "fail"), check("lint", "pass")]}),
    );
    assert!(finished
        .notice
        .unwrap()
        .contains("- Every check has finished on abcdef1: 1 passed, 1 still failing:\n  - test"));
    let again = run(
        &finished.state,
        json!({"checks": [check("test", "fail"), check("lint", "pass")]}),
    );
    assert_eq!(again.notice, None);
    // A rerun of the only failed check that fails again is a new failure.
    let rerun = run(
        &again.state,
        json!({"checks": [check("test", "pending"), check("lint", "pass")]}),
    );
    assert_eq!(rerun.notice, None);
    let refailed = run(
        &rerun.state,
        json!({"checks": [check("test", "fail"), check("lint", "pass")]}),
    );
    assert!(refailed
        .notice
        .unwrap()
        .contains("- Checks failed on abcdef1:"));
}

#[test]
fn a_rerun_beside_another_failure_is_told_once_every_check_finished() {
    let both = json!({"checks": [check("test", "fail"), check("lint", "fail")]});
    let failed = run(&primed(), both.clone());
    assert!(failed.notice.is_some());
    let rerun = run(
        &failed.state,
        json!({"checks": [check("test", "pending"), check("lint", "fail")]}),
    );
    assert_eq!(rerun.notice, None);
    let finished = run(
        &rerun.state,
        json!({"checks": [check("test", "pass"), check("lint", "fail")]}),
    );
    assert!(finished
        .notice
        .unwrap()
        .contains("- Every check has finished on abcdef1: 1 passed, 1 still failing:\n  - lint"));
}

#[test]
fn a_new_passing_check_wakes_again_and_checks_already_passed_at_the_start_never_wake() {
    let green = run(&primed(), json!({"checks": [check("test", "pass")]}));
    assert!(green.notice.unwrap().contains("- All 1 check passed"));
    let grew = run(
        &green.state,
        json!({"checks": [check("test", "pass"), check("deploy", "pass")]}),
    );
    assert!(grew.notice.unwrap().contains("- All 2 checks passed"));
    // An empty list (a failed checks read) keeps the passed state.
    let empty = run(&grew.state, json!({}));
    assert_eq!(empty.notice, None);
    let back = run(
        &empty.state,
        json!({"checks": [check("test", "pass"), check("deploy", "pass")]}),
    );
    assert_eq!(back.notice, None);

    let at_start = snapshot(json!({"checks": [check("test", "pass")],
        "mergeable": "CONFLICTING", "comments": [comment(1, "rev", "old")]}));
    let state = start_state(None, Some(&at_start), NOW);
    assert_eq!(step(7, URL, &state, Ok(&at_start), NOW).notice, None);
}

#[test]
fn a_github_head_without_checks_wakes_once_after_fifteen_minutes() {
    let state = primed();
    let early = step(7, URL, &state, Ok(&snapshot(json!({}))), NOW + 60_000);
    assert_eq!(early.notice, None);
    let late = step(
        7,
        URL,
        &early.state,
        Ok(&snapshot(json!({}))),
        NOW + NO_CHECKS_MS,
    );
    assert!(late.notice.unwrap().contains(
        "- No checks have reported on abcdef1 after 15 minutes. None may be configured to run on this change."
    ));
    let later = step(
        7,
        URL,
        &late.state,
        Ok(&snapshot(json!({}))),
        NOW + 2 * NO_CHECKS_MS,
    );
    assert_eq!(later.notice, None);
    let mut gitlab = snapshot(json!({}));
    gitlab["provider"] = json!("gitlab");
    let quiet = step(7, URL, &state, Ok(&gitlab), NOW + NO_CHECKS_MS);
    assert_eq!(quiet.notice, None);
}

#[test]
fn coderabbit_review_acknowledgements_never_wake() {
    let ack = "<!-- This is an auto-generated reply by CodeRabbit -->\n<details>\n<summary>✅ Actions performed</summary>\n\nReview triggered.\n\n> Note: CodeRabbit is an incremental review system.\n</details>";
    let state = primed();
    let quiet = run(
        &state,
        json!({"comments": [comment(5, "coderabbitai[bot]", ack)]}),
    );
    assert_eq!(quiet.notice, None);
    assert_eq!(quiet.state["seenComments"], json!(["5"]));
    let review = run(
        &state,
        json!({"comments": [comment(6, "coderabbitai[bot]", "Consider renaming this.")]}),
    );
    assert!(review.notice.is_some());
}

#[test]
fn ten_comment_only_notices_stop_the_watch() {
    let mut state = primed();
    let mut comments = Vec::new();
    for index in 1..=COMMENT_ONLY_LIMIT as i64 {
        comments.push(comment(index, "rev", "again"));
        let next = run(&state, json!({"comments": comments.clone()}));
        assert_eq!(next.stop, index == COMMENT_ONLY_LIMIT as i64);
        if next.stop {
            assert!(next.notice.unwrap().ends_with(
                "Alera stopped watching after 10 comment-only updates in a row. Call watch_pull_request to watch it again."
            ));
        }
        state = next.state;
    }
}

#[test]
fn eight_missing_reads_stop_and_host_failures_keep_the_watch() {
    let mut state = start_state(None, None, NOW);
    for attempt in 1..=READ_FAILURE_LIMIT {
        let next = step(7, URL, &state, Err(ReadFailure::Missing), NOW);
        assert_eq!(next.stop, attempt == READ_FAILURE_LIMIT);
        state = next.state;
        if attempt == READ_FAILURE_LIMIT {
            assert_eq!(next.notice.unwrap(), "Alera stopped watching pull request #7 (https://github.com/acme/app/pull/7) because it failed to read it from the host 8 times in a row. Check it yourself, and call watch_pull_request only if it is still open.");
        }
    }
    for failure in [ReadFailure::RateLimited, ReadFailure::Transient] {
        let next = step(7, URL, &start_state(None, None, NOW), Err(failure), NOW);
        assert_eq!(
            (next.stop, next.state["readFailures"].clone()),
            (false, json!(0))
        );
    }
    let mut state = start_state(None, None, NOW);
    state["readFailures"] = json!(READ_FAILURE_LIMIT - 1);
    let signed_out = json!({"authStatus": "notAuthenticated", "provider": "github", "review": null,
        "unavailableReason": "Sign in with gh auth login on the computer that owns this checkout."});
    let next = step(7, URL, &state, Ok(&signed_out), NOW);
    assert!(next.stop);
    assert_eq!(next.notice.unwrap(), "Alera stopped watching pull request #7 (https://github.com/acme/app/pull/7) because this computer cannot use the host: Sign in with gh auth login on the computer that owns this checkout. Fix that, then call watch_pull_request only if it is still open.");
}

#[test]
fn a_merge_or_close_ends_the_watch_with_a_wake() {
    let merged = run(&start_state(None, None, NOW), json!({"state": "MERGED"}));
    assert!(merged.stop);
    assert_eq!(merged.notice.unwrap(), "Pull request #7 (https://github.com/acme/app/pull/7) was merged into main, so Alera stopped watching it.");
    let closed = run(&start_state(None, None, NOW), json!({"state": "CLOSED"}));
    assert!(closed.stop);
    assert_eq!(closed.notice.unwrap(), "Pull request #7 (https://github.com/acme/app/pull/7) was closed without merging, so Alera stopped watching it. If it is reopened, call watch_pull_request to watch it again.");
}

#[test]
fn several_notices_for_one_chat_share_one_closing() {
    let one = format!("Update on pull request #7 (a):\n- x\n\n{WATCHING_FOOTER}");
    let two = "Pull request #8 (b) was merged into main, so Alera stopped watching it.".to_owned();
    let combined = combine_notices(&[one.clone(), two.clone()]);
    assert!(combined.starts_with("Update on pull request #7 (a):\n- x\n\nPull request #8"));
    assert!(combined
        .ends_with("call unwatch_pull_request for each first so the chat returns to their inbox."));
    assert!(!combined.contains(WATCHING_FOOTER));
    assert_eq!(combine_notices(std::slice::from_ref(&one)), one);
    assert_eq!(
        combine_notices(&[two.clone(), two.clone()]),
        format!("{two}\n\n{two}")
    );
}
