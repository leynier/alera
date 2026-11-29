//! The failure an Antigravity error step records, after T3 Code's
//! `AntigravityTurnOutcome.ts` (`1d4d9be3ff`, `f68d36d8aa`, `7c22e24e3f`,
//! `8261b23226`, `3e74a0aac5`). The runtime reports an upstream API failure
//! as a chat message and `end_turn`; its session log ends that turn with an
//! error step whose text is the Go harness's rendering of the Google API
//! error, which names the HTTP status, message, status and reset time.

use alera_provider_protocol::FailureClass;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

static API_ERROR_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Error (\d{3}), Message: ").expect("regex"));
static STATUS_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^([A-Z_]+|\d{3}[^,\n]*)").expect("regex"));
// Antigravity 1.5 with a Google account writes "STATUS (code NNN): message".
static STATUS_ERROR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^A-Z_])([A-Z_]+) \(code (\d{3})\): (\P{Cc}+)").expect("regex")
});
static RESET_TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bquotaResetTimeStamp:([^\s\]]+)").expect("regex"));
static DELAYS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
    let duration = r"((?:\d+(?:\.\d+)?(?:ns|us|µs|μs|ms|h|m|s))+)";
    [
        Regex::new(&format!(r"\bquotaResetDelay:{duration}")).expect("regex"),
        Regex::new(&format!(r"\bretryDelay:{duration}")).expect("regex"),
        Regex::new(&format!(r"\bResets in {duration}")).expect("regex"),
    ]
});
static DURATION_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d+(?:\.\d+)?)(ns|us|µs|μs|ms|h|m|s)").expect("regex"));
static QUOTA_EXHAUSTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\breason:QUOTA_EXHAUSTED\b").expect("regex"));
static INVALID_THINKING_SIGNATURE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bmessages\.\d+\.content\.\d+(?:\.thinking\.signature: Field required|: Invalid `signature` in `thinking` block)").expect("regex")
});

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TurnFailure {
    pub class: FailureClass,
    pub message: String,
    pub code: Option<String>,
    pub retryable: bool,
}

/// The failure of a turn that stopped with `stop_reason` after the error
/// step `error_text` (or none), or `None` when it did not fail.
pub(crate) fn turn_failure(
    stop_reason: Option<&str>,
    error_text: Option<&str>,
    reached_model: bool,
    now: DateTime<Utc>,
) -> Option<TurnFailure> {
    // The agent maps only the SDK's QUOTA_EXHAUSTED stop reason to `refusal`.
    if error_text.is_none() && stop_reason != Some("refusal") {
        return None;
    }
    let text = error_text.unwrap_or_default();
    let api = api_error(text).or_else(|| status_error(text));
    let reset = reset_at(text, now)
        .map(|at| format!(" It resets at {}.", at.format("%Y-%m-%d %H:%M UTC")))
        .unwrap_or_default();
    if stop_reason == Some("refusal") || QUOTA_EXHAUSTED.is_match(text) {
        return Some(TurnFailure {
            class: FailureClass::UsageLimit,
            message: format!("You have reached your Antigravity quota for this period.{reset}"),
            code: Some(
                api.map(|api| api.status)
                    .unwrap_or_else(|| "QUOTA_EXHAUSTED".into()),
            ),
            retryable: true,
        });
    }
    if INVALID_THINKING_SIGNATURE.is_match(text) {
        return Some(TurnFailure {
            class: FailureClass::Unknown,
            message: "Antigravity's saved conversation can no longer be sent to the model. Start a new chat, or edit an earlier message to continue from there.".into(),
            code: Some("INVALID_THINKING_SIGNATURE".into()),
            retryable: false,
        });
    }
    if let Some(url) = verification_url(text) {
        let at = url.map(|url| format!(" at {url}")).unwrap_or_default();
        return Some(TurnFailure {
            class: FailureClass::Auth,
            message: format!("Verify your Google account{at}, then retry this turn."),
            code: Some("VALIDATION_REQUIRED".into()),
            retryable: false,
        });
    }
    let Some(api) = api else {
        return Some(TurnFailure {
            class: FailureClass::Unknown,
            message: "Antigravity stopped this turn because of an error.".into(),
            code: None,
            retryable: false,
        });
    };
    let rate_limited = api.http == "429" || api.status == "RESOURCE_EXHAUSTED";
    // A 404 before the model answered is an unknown or unentitled model;
    // after, a transient edge error.
    let transient = api.http == "404" && reached_model;
    let http = api.http.parse::<u16>().unwrap_or_default();
    Some(TurnFailure {
        class: if rate_limited {
            FailureClass::UsageLimit
        } else {
            FailureClass::Unknown
        },
        message: if rate_limited && !reset.is_empty() {
            let stop = if api.message.ends_with('.') { "" } else { "." };
            format!("{}{stop}{reset}", api.message)
        } else {
            api.message
        },
        code: Some(api.status),
        retryable: rate_limited || transient || http >= 500,
    })
}

struct ApiError {
    http: String,
    message: String,
    status: String,
}

/// `Error NNN, Message: <message>, Status: <status>`, where a message stops
/// at the next error.
fn api_error(text: &str) -> Option<ApiError> {
    let starts: Vec<_> = API_ERROR_START.captures_iter(text).collect();
    for (index, start) in starts.iter().enumerate() {
        let whole = start.get(0)?;
        let end = starts
            .get(index + 1)
            .and_then(|next| next.get(0))
            .map_or(text.len(), |next| next.start());
        let span = &text[whole.end()..end];
        let Some(split) = span.find(", Status: ") else {
            continue;
        };
        let message = span[..split].trim();
        let Some(status) = STATUS_NAME.captures(&span[split + ", Status: ".len()..]) else {
            continue;
        };
        if message.is_empty() {
            continue;
        }
        return Some(ApiError {
            http: start[1].to_owned(),
            message: message.to_owned(),
            status: status[1].trim().to_owned(),
        });
    }
    None
}

fn status_error(text: &str) -> Option<ApiError> {
    let captures = STATUS_ERROR.captures(text)?;
    Some(ApiError {
        http: captures[2].to_owned(),
        message: captures[3].trim().to_owned(),
        status: captures[1].to_owned(),
    })
}

fn reset_at(text: &str, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    if let Some(stamp) = RESET_TIMESTAMP.captures(text) {
        if let Ok(at) = DateTime::parse_from_rfc3339(&stamp[1]) {
            return Some(at.with_timezone(&Utc));
        }
    }
    let delay = DELAYS.iter().find_map(|regex| {
        regex.captures_iter(text).find_map(|captures| {
            let matched = captures.get(1)?;
            let rest = &text[matched.end()..];
            let next = rest.chars().next();
            let bounded = match next {
                None => true,
                Some(c) if c.is_whitespace() || c == ']' => true,
                Some('.') => !rest[1..].starts_with(|c: char| c.is_ascii_digit()),
                Some(c) => !c.is_alphanumeric() && c != '_',
            };
            bounded.then(|| matched.as_str().to_owned())
        })
    })?;
    let mut millis = 0.0;
    for part in DURATION_PART.captures_iter(&delay) {
        let amount: f64 = part[1].parse().ok()?;
        millis += amount
            * match &part[2] {
                "ns" => 1e-6,
                "us" | "µs" | "μs" => 1e-3,
                "ms" => 1.0,
                "s" => 1_000.0,
                "m" => 60_000.0,
                "h" => 3_600_000.0,
                _ => 0.0,
            };
    }
    (millis > 0.0).then(|| now + chrono::Duration::milliseconds(millis.round() as i64))
}

/// Google's account verification error: a 403 `PERMISSION_DENIED` whose
/// details hold a `VALIDATION_REQUIRED` ErrorInfo, and its `validation_url`.
fn verification_url(text: &str) -> Option<Option<String>> {
    let mut search = 0;
    while let Some(found) = text[search..].find('{') {
        let start = search + found;
        search = start + 1;
        let Some(json) = balanced_object(&text[start..]) else {
            continue;
        };
        let Ok(response) = serde_json::from_str::<Value>(json) else {
            continue;
        };
        let error = &response["error"];
        if error["code"] != 403 || error["status"] != "PERMISSION_DENIED" {
            continue;
        }
        let info = error["details"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|detail| {
                detail["@type"] == "type.googleapis.com/google.rpc.ErrorInfo"
                    && detail["domain"] == "cloudcode-pa.googleapis.com"
                    && detail["reason"] == "VALIDATION_REQUIRED"
            });
        if let Some(info) = info {
            return Some(
                info.pointer("/metadata/validation_url")
                    .and_then(Value::as_str)
                    .filter(|url| url.starts_with("https://"))
                    .map(str::to_owned),
            );
        }
    }
    None
}

fn balanced_object(text: &str) -> Option<&str> {
    let (mut depth, mut in_string, mut escaped) = (0usize, false, false);
    for (index, c) in text.char_indices() {
        if in_string {
            match (escaped, c) {
                (true, _) => escaped = false,
                (false, '\\') => escaped = true,
                (false, '"') => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(&text[..=index]);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
#[path = "turn_failure_tests.rs"]
mod tests;
