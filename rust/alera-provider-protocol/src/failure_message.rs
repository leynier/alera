//! Curated text for failures whose raw message misleads, as T3 Code
//! ff9dca8931 and 74ffe35c73: a gateway's raw 413 page, and a managed Codex
//! policy refusing the thread's access mode, both of which a retry repeats.

/// What a failed turn shows when its message reads as an HTTP 413.
pub const REQUEST_TOO_LARGE_MESSAGE: &str = "This thread's request is too large for the provider (HTTP 413), so retrying fails the same way. Start a fresh session with /clear, or continue in a new thread.";

/// What a failed turn shows when `/compact` reaches a provider without
/// native compaction.
pub const COMPACTION_UNSUPPORTED_MESSAGE: &str =
    "This provider does not support /compact. Start a new thread to continue with a fresh context.";

/// The message a failed turn shows in place of `raw`, when `raw` is one of
/// the recognised shapes. The raw text stays out of the replacement.
pub fn curated_failure_message(raw: &str) -> Option<String> {
    if request_too_large(raw) {
        return Some(REQUEST_TOO_LARGE_MESSAGE.into());
    }
    access_requirement_rejection(raw).map(|(setting, value)| {
        format!(
            "Codex's managed requirements do not allow `{setting}` `{value}`, which this \
             thread's access mode uses. Switch the thread to an access mode the policy allows."
        )
    })
}

/// `413` at the start, optionally after `API Error`, `Error`, `HTTP` or
/// `status` and a colon, or a 413 reason phrase anywhere.
fn request_too_large(raw: &str) -> bool {
    const REASONS: [&str; 3] = [
        "Request Entity Too Large",
        "Payload Too Large",
        "Content Too Large",
    ];
    if REASONS.iter().any(|reason| raw.contains(reason)) {
        return true;
    }
    let mut rest = raw.trim_start();
    for prefix in ["api error", "error", "http", "status"] {
        // `raw` is any text a gateway sent, so the prefix length may fall
        // inside a character.
        let Some((head, tail)) = rest.split_at_checked(prefix.len()) else {
            continue;
        };
        if head.eq_ignore_ascii_case(prefix) {
            rest = tail.trim_start();
            rest = rest.strip_prefix(':').unwrap_or(rest).trim_start();
            break;
        }
    }
    rest.strip_prefix("413")
        .is_some_and(|after| !after.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// codex_config::ConstraintError::InvalidValue for a managed
/// `requirements.toml` or cloud policy: the setting and its refused value.
fn access_requirement_rejection(raw: &str) -> Option<(&str, &str)> {
    const MARKER: &str = "invalid value for `";
    let start = raw.find(MARKER)? + MARKER.len();
    let rest = &raw[start..];
    let (setting, rest) = rest.split_once("`: `")?;
    if !matches!(setting, "approval_policy" | "sandbox_mode") {
        return None;
    }
    let (value, rest) = rest.split_once('`')?;
    let valid = (1..=32).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_alphabetic());
    (valid && rest.starts_with(" is not in the allowed set ")).then_some((setting, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_http_413_reads_as_too_large() {
        for raw in [
            "413 Request Entity Too Large",
            "API Error: 413 <html><body>nginx</body></html>",
            "HTTP 413",
            "status: 413",
            "<html><head><title>413 Payload Too Large</title></head></html>",
        ] {
            assert_eq!(
                curated_failure_message(raw).as_deref(),
                Some(REQUEST_TOO_LARGE_MESSAGE),
                "{raw}"
            );
        }
        for raw in [
            "4130 tokens used",
            "Error: 500",
            "context window has 413k tokens",
            "请求过大",
            "Ошибка сервера",
            "é",
        ] {
            assert_eq!(curated_failure_message(raw), None, "{raw}");
        }
    }

    #[test]
    fn a_managed_access_policy_refusal_names_the_setting() {
        let raw = "invalid thread settings override: invalid value for `sandbox_mode`: \
                   `DangerFullAccess` is not in the allowed set [ReadOnly, WorkspaceWrite] \
                   (set by /etc/codex/requirements.toml)";
        let message = curated_failure_message(raw).unwrap();
        assert!(
            message.contains("`sandbox_mode` `DangerFullAccess`"),
            "{message}"
        );
        assert!(!message.contains("/etc/codex"), "{message}");
        assert!(!message.contains("Retry"), "{message}");
        let other = "invalid value for `model`: `x` is not in the allowed set [y]";
        assert_eq!(curated_failure_message(other), None);
    }
}
