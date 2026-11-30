use super::*;

fn now() -> DateTime<Utc> {
    DateTime::parse_from_rfc3339("2026-11-29T10:00:00Z")
        .unwrap()
        .with_timezone(&Utc)
}

#[test]
fn a_completed_turn_without_an_error_step_did_not_fail() {
    assert_eq!(turn_failure(Some("end_turn"), None, true, now()), None);
}

#[test]
fn a_502_fails_with_the_real_retryable_error() {
    let text = "agent error: Error 502, Message: upstream connect error, Status: 502 Bad Gateway\ngoroutine 1 [running]:";
    let failure = turn_failure(Some("end_turn"), Some(text), true, now()).unwrap();
    assert_eq!(failure.message, "upstream connect error");
    assert_eq!(failure.code.as_deref(), Some("502 Bad Gateway"));
    assert!(failure.retryable);
    assert_eq!(failure.class, FailureClass::Unknown);
}

#[test]
fn a_404_is_retryable_only_after_the_model_answered() {
    let text = "Error 404, Message: Requested entity was not found., Status: NOT_FOUND";
    assert!(
        turn_failure(None, Some(text), true, now())
            .unwrap()
            .retryable
    );
    assert!(
        !turn_failure(None, Some(text), false, now())
            .unwrap()
            .retryable
    );
}

#[test]
fn rate_limits_keep_their_reset_time() {
    let text = "Error 429, Message: Resource has been exhausted, Status: RESOURCE_EXHAUSTED [retryDelay:90s]";
    let failure = turn_failure(Some("end_turn"), Some(text), true, now()).unwrap();
    assert_eq!(failure.class, FailureClass::UsageLimit);
    assert_eq!(
        failure.message,
        "Resource has been exhausted. It resets at 2026-11-29 10:01 UTC."
    );
    let status =
        "RESOURCE_EXHAUSTED (code 429): You have exhausted your capacity. Resets in 4m42s.";
    let failure = turn_failure(None, Some(status), true, now()).unwrap();
    assert_eq!(failure.code.as_deref(), Some("RESOURCE_EXHAUSTED"));
    assert!(failure
        .message
        .ends_with("It resets at 2026-11-29 10:04 UTC."));
}

#[test]
fn a_quota_refusal_reads_as_the_quota_with_its_timestamp() {
    let text = "Error 429, Message: quota, Status: RESOURCE_EXHAUSTED reason:QUOTA_EXHAUSTED quotaResetTimeStamp:2026-11-30T00:00:00Z";
    let failure = turn_failure(Some("refusal"), Some(text), false, now()).unwrap();
    assert_eq!(
        failure.message,
        "You have reached your Antigravity quota for this period. It resets at 2026-11-30 00:00 UTC."
    );
    assert_eq!(failure.code.as_deref(), Some("RESOURCE_EXHAUSTED"));
    let typed = turn_failure(Some("refusal"), None, false, now()).unwrap();
    assert_eq!(typed.code.as_deref(), Some("QUOTA_EXHAUSTED"));
}

#[test]
fn account_verification_links_to_google() {
    let text = r#"Error 403 {"error":{"code":403,"status":"PERMISSION_DENIED","message":"x","details":[{"@type":"type.googleapis.com/google.rpc.ErrorInfo","domain":"cloudcode-pa.googleapis.com","reason":"VALIDATION_REQUIRED","metadata":{"validation_url":"https://accounts.google.com/verify"}}]}}"#;
    let failure = turn_failure(None, Some(text), false, now()).unwrap();
    assert_eq!(
        failure.message,
        "Verify your Google account at https://accounts.google.com/verify, then retry this turn."
    );
    assert_eq!(failure.class, FailureClass::Auth);
}

#[test]
fn an_unreadable_error_step_still_fails_the_turn() {
    let failure = turn_failure(Some("end_turn"), Some("panic: boom"), true, now()).unwrap();
    assert_eq!(
        failure.message,
        "Antigravity stopped this turn because of an error."
    );
}
