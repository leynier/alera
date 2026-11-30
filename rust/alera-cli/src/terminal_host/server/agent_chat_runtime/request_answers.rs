//! Checks a person's answers to a user-input request before the request is
//! resolved, since an adapter would otherwise pass unusable answers on to the
//! agent. A rejected answer leaves the request open for another try.

use alera_provider_protocol::UserInputAnswers;
use serde_json::{json, Map, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::commands::conflict;

fn invalid(message: String) -> HostError {
    conflict("invalidAnswers", message)
}

/// The answer's values: a string, a list of strings, or `{answers: [...]}`.
fn answer_values(question_id: &str, answer: &Value) -> HostResult<Vec<String>> {
    let list = match answer {
        Value::String(text) => return Ok(vec![text.clone()]),
        Value::Array(values) => values,
        Value::Object(object) => match object.get("answers") {
            Some(Value::Array(values)) if object.len() == 1 => values,
            _ => {
                return Err(invalid(format!(
                    "The answer to {question_id:?} must be text or a list of texts."
                )))
            }
        },
        _ => {
            return Err(invalid(format!(
                "The answer to {question_id:?} must be text or a list of texts."
            )))
        }
    };
    list.iter()
        .map(|value| {
            value.as_str().map(str::to_owned).ok_or_else(|| {
                invalid(format!(
                    "The answer to {question_id:?} must be text or a list of texts."
                ))
            })
        })
        .collect()
}

/// What a multi-select answered with nothing checked says, as T3 Code
/// 72e7e8b044.
const NONE_SELECTED: &str = "None selected";

/// A multi-select answered with an empty list: "none of these", unless the
/// question requires a choice.
fn none_selected(question: &Value, answer: Option<&Value>) -> bool {
    let list = match answer {
        Some(Value::Object(object)) => object.get("answers"),
        other => other,
    };
    question.get("multiSelect") == Some(&Value::Bool(true))
        && question.get("required") != Some(&Value::Bool(true))
        && list.and_then(Value::as_array).is_some_and(Vec::is_empty)
}

/// The answers to pass to the provider. Every key names a question; every
/// question the person answered gets a nonblank answer, as many as it takes,
/// from its options unless it accepts free text. An empty map skips the
/// request as a whole. A question stored with `required: false` may stay
/// unanswered.
pub(super) fn validated_answers(
    questions: &[Value],
    answers: &Map<String, Value>,
) -> HostResult<UserInputAnswers> {
    if answers.is_empty() {
        return Ok(UserInputAnswers::new());
    }
    let id_of = |question: &Value| {
        question
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if let Some(unknown) = answers.keys().find(|id| {
        !questions
            .iter()
            .any(|q| id_of(q).as_deref() == Some(id.as_str()))
    }) {
        return Err(invalid(format!(
            "This request asks no question {unknown:?}."
        )));
    }
    let mut validated = UserInputAnswers::new();
    for question in questions {
        let Some(id) = id_of(question) else {
            continue;
        };
        let values = match answers.get(&id) {
            Some(answer) => answer_values(&id, answer)?,
            None => Vec::new(),
        };
        let given: Vec<&String> = values
            .iter()
            .filter(|value| !value.trim().is_empty())
            .collect();
        if none_selected(question, answers.get(&id)) {
            validated.insert(id, json!([NONE_SELECTED]));
            continue;
        }
        if given.is_empty() {
            if question.get("required") == Some(&Value::Bool(false)) {
                if let Some(answer) = answers.get(&id) {
                    validated.insert(id, answer.clone());
                }
                continue;
            }
            return Err(invalid(format!("Answer the question {id:?}.")));
        }
        let multi_select = question.get("multiSelect").and_then(Value::as_bool) == Some(true);
        if !multi_select && given.len() > 1 {
            return Err(invalid(format!("The question {id:?} takes one answer.")));
        }
        let options = question
            .get("options")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        // A question without options can only be answered in free text.
        let custom = options.is_empty()
            || question.get("allowCustomAnswer").and_then(Value::as_bool) == Some(true);
        if !custom {
            let offered = |text: &str| {
                options.iter().any(|option| {
                    ["value", "label"]
                        .into_iter()
                        .any(|key| option.get(key).and_then(Value::as_str) == Some(text))
                })
            };
            if let Some(other) = given.iter().find(|value| !offered(value)) {
                return Err(invalid(format!(
                    "{other:?} is not an option of the question {id:?}."
                )));
            }
        }
        let answer = match answers.get(&id) {
            Some(Value::Object(object)) => object["answers"].clone(),
            Some(answer) => answer.clone(),
            None => Value::Null,
        };
        validated.insert(id, answer);
    }
    Ok(validated)
}

/// The user message that answers questions by message: `question\nanswer`
/// per answered question, a list joined with `, `, blocks apart by a blank
/// line. Every key names a question; each answer is nonblank text or a list
/// of nonblank texts, and only a question stored with `required: false`
/// may go unanswered or be answered `""`.
pub(super) fn message_answer_text(
    questions: &[Value],
    answers: &Map<String, Value>,
) -> HostResult<String> {
    let id_of = |question: &Value| {
        question
            .get("id")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    if let Some(unknown) = answers.keys().find(|id| {
        !questions
            .iter()
            .any(|q| id_of(q).as_deref() == Some(id.as_str()))
    }) {
        return Err(invalid(format!(
            "This request asks no question {unknown:?}."
        )));
    }
    let mut blocks = Vec::new();
    for question in questions {
        let Some(id) = id_of(question) else {
            continue;
        };
        let values = match answers.get(&id) {
            Some(answer) => answer_values(&id, answer)?,
            None => Vec::new(),
        };
        let mut given: Vec<&str> = values.iter().map(|value| value.trim()).collect();
        if none_selected(question, answers.get(&id)) {
            given = vec![NONE_SELECTED];
        }
        if given.iter().all(|value| value.is_empty()) {
            if question.get("required") == Some(&Value::Bool(false)) && given.len() <= 1 {
                continue;
            }
            return Err(invalid(format!("Answer the question {id:?}.")));
        }
        if given.iter().any(|value| value.is_empty()) {
            return Err(invalid(format!(
                "Every answer to the question {id:?} needs text."
            )));
        }
        let prompt = question
            .get("question")
            .and_then(Value::as_str)
            .filter(|text| !text.trim().is_empty())
            .or_else(|| question.get("header").and_then(Value::as_str))
            .unwrap_or(id.as_str())
            .trim();
        blocks.push(format!("{prompt}\n{}", given.join(", ")));
    }
    if blocks.is_empty() {
        return Err(invalid("Enter an answer before sending.".into()));
    }
    Ok(blocks.join("\n\n"))
}

#[cfg(test)]
#[path = "request_answers_message_tests.rs"]
mod message_tests;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn questions() -> Vec<Value> {
        vec![
            json!({"id": "target", "question": "Which target?", "options": [
                {"label": "Staging", "description": ""},
                {"label": "Production", "description": "", "value": "prod"},
            ]}),
            json!({"id": "checks", "question": "Which checks?", "multiSelect": true,
                "allowCustomAnswer": true, "options": [{"label": "Lint", "description": ""}]}),
            json!({"id": "note", "question": "Anything else?"}),
        ]
    }

    fn check(answers: Value) -> HostResult<UserInputAnswers> {
        validated_answers(&questions(), answers.as_object().unwrap())
    }

    fn code(error: HostError) -> String {
        error.wire_response(1)["errorCode"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    #[test]
    fn complete_answers_pass_and_the_nested_form_is_flattened() {
        let answers = check(json!({
            "target": "prod",
            "checks": {"answers": ["Lint", "Typecheck"]},
            "note": ["Ship it"],
        }))
        .unwrap();
        assert_eq!(answers["target"], json!("prod"));
        assert_eq!(answers["checks"], json!(["Lint", "Typecheck"]));
        assert_eq!(answers["note"], json!(["Ship it"]));
        // The label also names an option that has a value.
        assert!(check(json!({"target": "Production", "checks": "Lint", "note": "x"})).is_ok());
    }

    #[test]
    fn an_empty_map_skips_the_request() {
        assert!(check(json!({})).unwrap().is_empty());
    }

    #[test]
    fn unusable_answers_are_rejected() {
        for answers in [
            json!({"target": "Staging", "checks": "Lint", "note": "x", "other": "y"}),
            json!({"target": "Staging", "checks": "Lint"}),
            json!({"target": " ", "checks": "Lint", "note": "x"}),
            json!({"target": "Preview", "checks": "Lint", "note": "x"}),
            json!({"target": ["Staging", "prod"], "checks": "Lint", "note": "x"}),
            json!({"target": 3, "checks": "Lint", "note": "x"}),
            json!({"target": {"answers": "Staging"}, "checks": "Lint", "note": "x"}),
        ] {
            let error = check(answers.clone()).unwrap_err();
            assert_eq!(code(error), "invalidAnswers", "{answers}");
        }
    }

    #[test]
    fn an_unchecked_multi_select_answers_none_selected_unless_required() {
        let answers = check(json!({"target": "Staging", "checks": [], "note": "x"})).unwrap();
        assert_eq!(answers["checks"], json!(["None selected"]));
        let answers =
            check(json!({"target": "Staging", "checks": {"answers": []}, "note": "x"})).unwrap();
        assert_eq!(answers["checks"], json!(["None selected"]));
        let required = vec![
            json!({"id": "checks", "question": "Which?", "multiSelect": true,
            "required": true, "options": [{"label": "Lint", "description": ""}]}),
        ];
        let error =
            validated_answers(&required, json!({"checks": []}).as_object().unwrap()).unwrap_err();
        assert_eq!(code(error), "invalidAnswers");
        let text = message_answer_text(&questions(), json!({"checks": []}).as_object().unwrap());
        assert!(text.is_err(), "the other questions still need answers");
        let text = message_answer_text(
            &questions()[1..2],
            json!({"checks": []}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(text, "Which checks?\nNone selected");
    }

    #[test]
    fn an_optional_question_may_stay_unanswered() {
        let questions = vec![
            json!({"id": "a", "question": "A?"}),
            json!({"id": "b", "question": "B?", "required": false}),
        ];
        let answers = validated_answers(&questions, json!({"a": "yes"}).as_object().unwrap());
        assert_eq!(answers.unwrap().len(), 1);
    }
}
