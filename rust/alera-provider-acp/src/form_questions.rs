//! The questions of an elicitation form's `requestedSchema`, after T3 Code
//! `f016a16b39`, `1e6a251871`, `fd5cb99401` and `b35c9702f9`: an `enum`,
//! `oneOf` or `anyOf` field is a choice question, an array of them a
//! multi-select, a `<id>_other` or `<id>__other` companion folds into its
//! question's custom answer, and a field the schema does not require may be
//! left blank.

use alera_provider_protocol::{UserInputOption, UserInputQuestion};
use serde_json::{Map, Value};

/// The companion key of `id` in `properties`, if the form has one.
pub(crate) fn companion_of<'a>(properties: &'a Map<String, Value>, id: &str) -> Option<&'a str> {
    [format!("{id}__other"), format!("{id}_other")]
        .into_iter()
        .find_map(|key| properties.get_key_value(&key).map(|(key, _)| key.as_str()))
}

/// Whether `id` is the companion of another field of the form.
fn is_companion(properties: &Map<String, Value>, id: &str) -> bool {
    let base = id
        .strip_suffix("__other")
        .or_else(|| id.strip_suffix("_other"));
    base.is_some_and(|base| {
        properties
            .get(base)
            .is_some_and(|field| !choices(field).is_empty())
    })
}

/// The choices of a field: `enum` (with `enumNames`), or `oneOf`/`anyOf`
/// entries with a `const`, read from the field or its array `items`.
pub(crate) fn choices(field: &Value) -> Vec<UserInputOption> {
    let source = if field.get("type").and_then(Value::as_str) == Some("array") {
        field.get("items").unwrap_or(&Value::Null)
    } else {
        field
    };
    if let Some(values) = source.get("enum").and_then(Value::as_array) {
        let names = source.get("enumNames").and_then(Value::as_array);
        return values
            .iter()
            .enumerate()
            .filter_map(|(index, value)| {
                let value = value.as_str()?;
                let label = names
                    .and_then(|names| names.get(index))
                    .and_then(Value::as_str)
                    .unwrap_or(value);
                Some(option(label, None, value))
            })
            .collect();
    }
    ["oneOf", "anyOf"]
        .iter()
        .find_map(|key| source.get(*key).and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(|choice| {
            let value = choice.get("const")?.as_str()?;
            let label = choice.get("title").and_then(Value::as_str).unwrap_or(value);
            Some(option(label, choice.get("description"), value))
        })
        .collect()
}

fn option(label: &str, description: Option<&Value>, value: &str) -> UserInputOption {
    let description = description
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(label);
    UserInputOption {
        label: label.to_owned(),
        description: description.to_owned(),
        value: Some(value.to_owned()),
    }
}

pub(crate) fn schema_questions(schema: &Value) -> Vec<UserInputQuestion> {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return Vec::new();
    };
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|ids| ids.iter().filter_map(Value::as_str).collect::<Vec<_>>())
        .unwrap_or_default();
    properties
        .iter()
        .filter(|(id, _)| !is_companion(properties, id))
        .map(|(id, field)| {
            let options = choices(field);
            let title = field.get("title").and_then(Value::as_str);
            let description = field.get("description").and_then(Value::as_str);
            UserInputQuestion {
                id: id.clone(),
                header: title.unwrap_or(id).to_owned(),
                question: description.or(title).unwrap_or(id).to_owned(),
                allow_custom_answer: Some(
                    options.is_empty() || companion_of(properties, id).is_some(),
                ),
                initial_answer: field
                    .get("default")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                multi_select: field.get("type").and_then(Value::as_str) == Some("array")
                    && !options.is_empty(),
                required: Some(required.contains(&id.as_str())),
                options,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::schema_questions;
    use serde_json::json;

    #[test]
    fn choice_fields_become_choice_questions_and_companions_fold() {
        let schema = json!({
            "type": "object",
            "required": ["q1", "tags"],
            "properties": {
                "q1": {"type": "string", "title": "Pick a color", "oneOf": [
                    {"const": "red", "title": "Red", "description": "Warm"},
                    {"const": "blue", "title": "Blue"},
                ]},
                "q1__other": {"type": "string", "title": "Other (type your own)"},
                "tags": {"type": "array", "items": {"enum": ["a", "b"], "enumNames": ["A", "B"]}},
                "note": {"type": "string", "description": "Anything else?"},
            },
        });
        let questions = schema_questions(&schema);
        assert_eq!(questions.len(), 3, "the companion is not a question");
        let color = questions.iter().find(|q| q.id == "q1").unwrap();
        assert_eq!(color.options.len(), 2);
        assert_eq!(color.options[0].value.as_deref(), Some("red"));
        assert_eq!(color.options[0].description, "Warm");
        assert_eq!(color.allow_custom_answer, Some(true));
        assert_eq!(color.required, Some(true));
        let tags = questions.iter().find(|q| q.id == "tags").unwrap();
        assert!(tags.multi_select);
        assert_eq!(tags.options[1].label, "B");
        assert_eq!(tags.allow_custom_answer, Some(false));
        let note = questions.iter().find(|q| q.id == "note").unwrap();
        assert_eq!(note.required, Some(false));
        assert_eq!(note.allow_custom_answer, Some(true));
        assert_eq!(note.question, "Anything else?");
    }
}
