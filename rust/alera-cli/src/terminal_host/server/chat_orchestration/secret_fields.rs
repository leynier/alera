//! The parts of a `requestSecret` ask that T3 Code added: `fields` (up to 8
//! named single-line values in one card, each masked or plain), a sign-in
//! `url` shown as a button, and the notes on answers that saved nothing.
//! None of these carries a secret value.

use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

pub(crate) const MAX_FIELDS: usize = 8;
const MAX_FIELD_NAME: usize = 32;
const MAX_FIELD_LABEL_CHARS: usize = 200;
const MAX_URL_CHARS: usize = 2_000;

pub(super) const DECLINED_NOTE: &str = "The person declined. Don't ask for it in chat or another way; say what's blocked and go on without it.";
pub(super) const CANCELLED_NOTE: &str =
    "The card closed with the turn. Ask again only if the secret is still needed.";

/// A value the person pasted in the chat. Its `Debug` never shows it, so a
/// logged request cannot leak it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PastedValue(pub String);

impl std::fmt::Debug for PastedValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PastedValue(<redacted>)")
    }
}

/// One value of a multi-value card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SecretField {
    pub name: String,
    pub label: String,
    pub placeholder: Option<String>,
    /// False shows the typed value, such as an email.
    pub secret: bool,
}

fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    name.len() <= MAX_FIELD_NAME
        && chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn trimmed(value: &Value, key: &str) -> HostResult<Option<String>> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.trim().to_owned()).filter(|t| !t.is_empty())),
        Some(_) => Err(HostError::format(format!("fields.{key} must be a string"))),
    }
}

/// `fields`: 1 to 8 `{name, label, placeholder?, secret?}` with unique names
/// (`^[A-Za-z][A-Za-z0-9_]{0,31}$`). A JSON string holding the list is read too.
pub(crate) fn parse_fields(value: Option<&Value>) -> HostResult<Option<Vec<SecretField>>> {
    let value = match value {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(raw)) => {
            serde_json::from_str(raw).map_err(|_| HostError::format("fields must be a list"))?
        }
        Some(value) => value.clone(),
    };
    let list = value
        .as_array()
        .ok_or_else(|| HostError::format("fields must be a list"))?;
    if list.is_empty() || list.len() > MAX_FIELDS {
        return Err(HostError::format("fields holds 1 to 8 values"));
    }
    let mut fields: Vec<SecretField> = Vec::new();
    for item in list {
        if !item.is_object() {
            return Err(HostError::format("each field must be an object"));
        }
        let name = trimmed(item, "name")?
            .filter(|name| valid_name(name))
            .ok_or_else(|| {
                HostError::format(
                    "each field needs a name: a letter, then up to 31 letters, digits or _",
                )
            })?;
        if fields.iter().any(|field| field.name == name) {
            return Err(HostError::format("Field names must be unique."));
        }
        let label =
            trimmed(item, "label")?.ok_or_else(|| HostError::format("each field needs a label"))?;
        if label.chars().count() > MAX_FIELD_LABEL_CHARS {
            return Err(HostError::format("a field label is too long"));
        }
        let secret = match item.get("secret") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(secret)) => *secret,
            Some(_) => return Err(HostError::format("fields.secret must be a boolean")),
        };
        fields.push(SecretField {
            name,
            label,
            placeholder: trimmed(item, "placeholder")?,
            secret,
        });
    }
    Ok(Some(fields))
}

/// A sign-in or setup page: an http(s) URL.
pub(crate) fn parse_url(value: Option<String>) -> HostResult<Option<String>> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let invalid = || HostError::format("url must be an http(s) URL");
    if raw.chars().count() > MAX_URL_CHARS {
        return Err(invalid());
    }
    let parsed = url::Url::parse(&raw).map_err(|_| invalid())?;
    if !matches!(parsed.scheme(), "https" | "http") || parsed.host_str().is_none() {
        return Err(invalid());
    }
    Ok(Some(parsed.to_string()))
}

/// The card's questions: one masked `value`, or one per field. The first
/// carries the card's `url` and the single field's placeholder.
pub(super) fn questions(
    label: &str,
    reason: &str,
    placeholder: Option<String>,
    fields: Option<&[SecretField]>,
    url: Option<&str>,
) -> Vec<Value> {
    let mut questions = match fields {
        None => {
            let mut question = json!({
                "id": "value",
                "header": label,
                "question": reason,
                "masked": true,
            });
            if let Some(placeholder) = placeholder {
                question["placeholder"] = json!(placeholder);
            }
            vec![question]
        }
        Some(fields) => fields
            .iter()
            .map(|field| {
                let mut question = json!({
                    "id": field.name,
                    "header": field.label,
                    "question": field.label,
                    "masked": field.secret,
                });
                if let Some(placeholder) = &field.placeholder {
                    question["placeholder"] = json!(placeholder);
                }
                question
            })
            .collect(),
    };
    if let (Some(url), Some(first)) = (url, questions.first_mut()) {
        first["url"] = json!(url);
    }
    questions
}

/// An answer that saved nothing, with what to do next.
pub(super) fn unsaved(status: &str) -> Value {
    let note = match status {
        "declined" => DECLINED_NOTE,
        _ => CANCELLED_NOTE,
    };
    json!({"status": status, "note": note})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_are_named_unique_and_at_most_eight() {
        let fields = parse_fields(Some(&json!([
            {"name": "email", "label": "Email", "secret": false},
            {"name": "password", "label": "Password", "placeholder": "hunter"}
        ])))
        .unwrap()
        .unwrap();
        assert_eq!(fields.len(), 2);
        assert!(!fields[0].secret && fields[1].secret);
        assert_eq!(fields[1].placeholder.as_deref(), Some("hunter"));
        let raw = json!("[{\"name\":\"a\",\"label\":\"A\"}]");
        assert_eq!(parse_fields(Some(&raw)).unwrap().unwrap().len(), 1);
        for bad in [
            json!([]),
            json!([{"name": "1a", "label": "A"}]),
            json!([{"name": "a", "label": ""}]),
            json!([{"name": "a", "label": "A"}, {"name": "a", "label": "B"}]),
            json!((0..9)
                .map(|i| json!({"name": format!("f{i}"), "label": "F"}))
                .collect::<Vec<_>>()),
        ] {
            assert!(parse_fields(Some(&bad)).is_err(), "{bad}");
        }
        assert_eq!(parse_fields(None).unwrap(), None);
    }

    #[test]
    fn a_url_is_http_and_rides_on_the_first_question() {
        assert!(parse_url(Some("javascript:alert(1)".into())).is_err());
        assert!(parse_url(Some("not a url".into())).is_err());
        let url = parse_url(Some("https://dash.example.com/tokens".into()))
            .unwrap()
            .unwrap();
        let single = questions("Token", "Deploy", Some("tok".into()), None, Some(&url));
        assert_eq!(single[0]["id"], "value");
        assert_eq!(single[0]["url"], url);
        assert_eq!(single[0]["placeholder"], "tok");
        let fields = parse_fields(Some(&json!([
            {"name": "user", "label": "User", "secret": false},
            {"name": "pass", "label": "Password"}
        ])))
        .unwrap()
        .unwrap();
        let multi = questions("Login", "Sign in", None, Some(&fields), None);
        assert_eq!(multi.len(), 2);
        assert_eq!(
            (multi[0]["masked"].clone(), multi[1]["masked"].clone()),
            (json!(false), json!(true))
        );
        assert!(multi[0].get("url").is_none());
        assert_eq!(unsaved("declined")["note"], DECLINED_NOTE);
        let pasted = PastedValue("synthetic-test-value-0042".into());
        assert_eq!(format!("{pasted:?}"), "PastedValue(<redacted>)");
    }
}
