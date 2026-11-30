//! How strongly a `runtime.warning` notice asks for attention, after T3 Code
//! `f22d01bf77`: a notice an agent marks as info is not shown as a warning.

use serde_json::Value;

/// The payload key that carries a notice's level.
pub const NOTICE_LEVEL_KEY: &str = "level";

/// The level of an agent's notice severity. Severity is an open set, so an
/// unknown or missing value gets the plain, info presentation.
pub fn notice_level(severity: Option<&str>) -> &'static str {
    match severity.map(str::trim) {
        Some(level) if level.eq_ignore_ascii_case("warning") => "warning",
        Some(level) if level.eq_ignore_ascii_case("error") => "error",
        _ => "info",
    }
}

/// The level a `runtime.warning` payload names, if it names a known one.
pub fn payload_notice_level(payload: &Value) -> Option<&'static str> {
    let level = payload.get(NOTICE_LEVEL_KEY)?.as_str()?;
    Some(notice_level(Some(level)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unknown_and_missing_severities_are_info() {
        assert_eq!(notice_level(Some("warning")), "warning");
        assert_eq!(notice_level(Some(" Error ")), "error");
        assert_eq!(notice_level(Some("info")), "info");
        assert_eq!(notice_level(Some("success")), "info");
        assert_eq!(notice_level(None), "info");
        assert_eq!(
            payload_notice_level(&json!({"level":"warning"})),
            Some("warning")
        );
        assert_eq!(payload_notice_level(&json!({"message":"m"})), None);
    }
}
