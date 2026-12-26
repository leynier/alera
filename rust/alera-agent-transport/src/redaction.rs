//! Masks credentials in text a provider process produced, such as the stderr
//! tail an exit error carries, before it reaches a log, an error report or the
//! chat.
//!
//! The rules only recognize credential shapes: a key whose name ends in a
//! credential word, an authorization scheme, a well-known token prefix or URL
//! user info. A secret printed with none of these beside it stays visible.

use std::ops::Range;
use std::sync::OnceLock;

use regex::{Captures, Regex};

/// The marker that replaces every masked value.
pub const REDACTED: &str = "[redacted]";

/// `key=value` and `key: value`, quoted or not. The key may be compound, as in
/// `OPENAI_API_KEY`, `client_secret`, `clientSecret` or `X-Auth-Token`, but must
/// end in a credential word, so `max_tokens` or `passwordless` stay readable.
/// An authorization scheme before the value is kept.
fn keyed_secret_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"(?i)(?P<key>[a-z0-9_-]*(?:api[_-]?key|access[_-]?key|secret[_-]?key|private[_-]?key",
            r"|token|secret|password|passwd|credential|authorization))(?-u:\b)",
            r#"(?P<separator>["']?[ \t]*[:=][ \t]*)"#,
            r"(?P<scheme>(?:bearer|basic)[ \t]+)?",
            r#"(?P<value>"(?:[^"\\\r\n]|\\.)+"|'(?:[^'\\\r\n]|\\.)+'|["']?[^\s"',;})]+)"#,
        ))
        .expect("keyed secret pattern is valid")
    })
}

/// The whole value of an `Authorization` header, because every part of it may
/// be the credential. A quoted value or a list ends where it closes. A bare one
/// is the scheme and its credential; only schemes known to add `name=value`
/// parts after commas take those too, so other text after a comma stays.
fn authorization_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        // A JSON string inside another: `\"` closes it, `\\\"` is a quote in it.
        let escaped = r#"\\"(?:\\\\\\"|\\[^"\r\n]|[^"\\\r\n])*"#;
        let quoted = r#""(?:[^"\\\r\n]|\\.)*"?|'(?:[^'\\\r\n]|\\.)*'?"#;
        let word = r#"(?:[^\s"',;})\\]|\\[^"\s])+"#;
        // The list of signed headers in an AWS signature has semicolons.
        let part = format!(r#"[\w-]+=(?:{escaped}(?:\\")?|{quoted}|(?:;|{word})+)"#);
        // A header may go on in the next line, which then starts with a space.
        let gap = r"(?:[ \t]|\r?\n[ \t])";
        Regex::new(&format!(
            concat!(
                r#"(?i)authorization\\*["']?[ \t]*[:=][ \t]*(?:(?P<nested>{escaped})|(?P<value>{quoted}"#,
                r"|\[[^\]\r\n]*\]?",
                r"|(?:digest|oauth|hawk|mac|signature|vapid|hoba|mutual|gnap|dpop|concealed",
                r"|privatetoken|\w+-[\w-]+){gap}+{part}(?:[ \t]*,{gap}*{part})*)",
                r"|(?:bearer|basic)[ \t]+(?P<credential>{word})",
                r"|(?P<words>{word}(?P<rest>[ \t]+{word})?))",
            ),
            escaped = escaped,
            quoted = quoted,
            word = word,
            part = part,
            gap = gap,
        ))
        .expect("authorization pattern is valid")
    })
}

/// Where the values of the `Authorization` headers in `text` are.
fn authorization_values(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(caps) = authorization_pattern().captures_at(text, at) {
        let value = ["nested", "value", "credential", "words"]
            .iter()
            .find_map(|name| caps.name(name))
            .expect("one of the forms matched");
        // The second word may be the name of the next header.
        at = caps.name("rest").map_or(value.end(), |rest| rest.start());
        found.push(if caps.name("nested").is_some() {
            value.start() + 2..value.end()
        } else {
            inside_quotes(text, value.range())
        });
    }
    found
}

fn bearer_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)(?-u:\b)(?:bearer[ \t]+)+(?P<token>[A-Za-z0-9._~+/=-]+)")
            .expect("bearer pattern is valid")
    })
}

/// OpenAI and Anthropic `sk-` keys, GitHub tokens and Slack tokens.
fn prefixed_token_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(concat!(
            r"(?-u:\b)(?:sk-[A-Za-z0-9][A-Za-z0-9_-]{7,}|gh[opsur]_[A-Za-z0-9]{8,}",
            r"|github_pat_[A-Za-z0-9_]{8,}|xox[a-z]-[A-Za-z0-9-]{8,})(?-u:\b)",
        ))
        .expect("prefixed token pattern is valid")
    })
}

fn url_user_info_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        Regex::new(r"(?i)(?-u:\b)(?P<scheme>[a-z][a-z0-9+.-]*)://(?P<user>[^\s/?#@]+)@")
            .expect("URL user info pattern is valid")
    })
}

/// Replaces every recognizable credential in `text` with [`REDACTED`].
pub fn redact_secrets(text: &str) -> String {
    let output = url_user_info_pattern().replace_all(text, |caps: &Captures<'_>| {
        let scheme = &caps["scheme"];
        // A bare user name is only an account, but an HTTP user name is often
        // a token and any password is a secret.
        let secret = caps["user"].contains(':')
            || scheme.eq_ignore_ascii_case("http")
            || scheme.eq_ignore_ascii_case("https");
        if secret {
            format!("{scheme}://{REDACTED}@")
        } else {
            caps[0].to_string()
        }
    });
    // These rules read the same text and what they find is joined, so none can
    // hide from another the name that tells it where a secret is.
    let mut found = authorization_values(&output);
    for (pattern, name) in [
        (keyed_secret_pattern(), "value"),
        (bearer_pattern(), "token"),
    ] {
        found.extend(
            pattern
                .captures_iter(&output)
                .filter_map(|caps| caps.name(name))
                .map(|value| inside_quotes(&output, value.range())),
        );
    }
    let output = mask_ranges(&output, found);
    prefixed_token_pattern()
        .replace_all(&output, REDACTED)
        .into_owned()
}

fn mask_ranges(text: &str, mut ranges: Vec<Range<usize>>) -> String {
    ranges.sort_by_key(|range| range.start);
    let mut output = String::with_capacity(text.len());
    let mut end = 0;
    for range in ranges {
        if range.start >= end {
            output.push_str(&text[end..range.start]);
            output.push_str(REDACTED);
        }
        end = end.max(range.end);
    }
    output.push_str(&text[end..]);
    output
}

/// Leaves the quotes around a masked value so JSON and similar output keeps
/// its shape.
fn inside_quotes(text: &str, range: Range<usize>) -> Range<usize> {
    let value = &text[range.clone()];
    let Some(quote) = value
        .chars()
        .next()
        .filter(|first| matches!(first, '"' | '\''))
    else {
        return range;
    };
    let closed = value.len() > 1 && value.ends_with(quote);
    range.start + 1..range.end - usize::from(closed)
}

#[cfg(test)]
#[path = "redaction_tests.rs"]
mod tests;
