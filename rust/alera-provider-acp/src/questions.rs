use crate::antigravity_questions::antigravity_question;
use crate::config::AcpFlavor;
use crate::mapping_values::permission_kind;
use alera_provider_protocol::{RequestKind, UserInputOption, UserInputQuestion};
use serde_json::Value;

/// The request kind of an agent request and the questions it asks. An
/// Antigravity `interaction_*` permission request is a single-choice
/// question, not an approval.
pub(crate) fn classify_request(
    method: &str,
    params: &Value,
    flavor: AcpFlavor,
) -> (RequestKind, Vec<UserInputQuestion>) {
    let kind = match method {
        "session/request_permission" => {
            if flavor == AcpFlavor::Antigravity {
                if let Some(question) = antigravity_question(params) {
                    return (RequestKind::ToolUserInput, vec![question]);
                }
            }
            permission_kind(params)
        }
        "ask_user" | "ask_user_question" | "x.ai/ask_user_question" | "_x.ai/ask_user_question" => {
            RequestKind::ToolUserInput
        }
        "elicitation/create" | "session/elicitation" | "_session/elicitation" => {
            RequestKind::McpElicitationApproval
        }
        _ => RequestKind::Unknown,
    };
    let mut questions = extract_questions(params);
    if flavor == AcpFlavor::Antigravity && kind == RequestKind::McpElicitationApproval {
        number_ask_questions(&mut questions, params);
    }
    (kind, questions)
}

/// agy's `ask_question` puts each question in its field's title and only a
/// count in the message, so the title is the card's body and the header
/// numbers it (T3 Code `744ff6c8cb`).
fn number_ask_questions(questions: &mut [UserInputQuestion], params: &Value) {
    let properties = params.pointer("/requestedSchema/properties");
    for (index, question) in questions.iter_mut().enumerate() {
        let Some(field) = properties.and_then(|properties| properties.get(&question.id)) else {
            continue;
        };
        let title = field.get("title").and_then(Value::as_str).map(str::trim);
        let described = field
            .get("description")
            .and_then(Value::as_str)
            .is_some_and(|text| !text.trim().is_empty());
        if let (Some(title), false) = (title.filter(|title| !title.is_empty()), described) {
            question.header = format!("Question {}", index + 1);
            question.question = title.to_owned();
        }
    }
}

pub(crate) fn extract_questions(params: &Value) -> Vec<UserInputQuestion> {
    if let Some(questions) = params.get("questions").and_then(Value::as_array) {
        return questions
            .iter()
            .enumerate()
            .map(|(index, question)| {
                let id = question
                    .get("id")
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("question-{}", index + 1));
                let text = question
                    .get("question")
                    .or_else(|| question.get("prompt"))
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_owned();
                let options = question
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|values| {
                        values
                            .iter()
                            .filter_map(|option| {
                                let label = option
                                    .get("label")
                                    .or_else(|| option.get("name"))
                                    .or_else(|| option.get("value"))
                                    .and_then(Value::as_str)?
                                    .to_owned();
                                Some(UserInputOption {
                                    description: option
                                        .get("description")
                                        .and_then(Value::as_str)
                                        .unwrap_or(&label)
                                        .to_owned(),
                                    value: option
                                        .get("id")
                                        .or_else(|| option.get("value"))
                                        .and_then(Value::as_str)
                                        .map(ToOwned::to_owned),
                                    label,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                UserInputQuestion {
                    id,
                    header: question
                        .get("header")
                        .or_else(|| question.get("title"))
                        .and_then(Value::as_str)
                        .unwrap_or("Answer")
                        .to_owned(),
                    question: text,
                    options,
                    allow_custom_answer: Some(true),
                    initial_answer: question
                        .get("initialAnswer")
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned),
                    multi_select: question
                        .get("multiSelect")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    required: question
                        .get("required")
                        .and_then(Value::as_bool)
                        .or_else(|| {
                            question
                                .get("optional")
                                .and_then(Value::as_bool)
                                .map(|optional| !optional)
                        }),
                }
            })
            .collect();
    }
    params
        .get("requestedSchema")
        .map(crate::form_questions::schema_questions)
        .unwrap_or_default()
}

#[cfg(test)]
mod ask_question_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn antigravity_ask_questions_show_their_titles_numbered() {
        let params = json!({"mode":"form","message":"2 questions","requestedSchema":{
        "type":"object","properties":{
            "q1":{"type":"string","title":"Which database?"},
            "q2":{"type":"string","title":"Port","description":"The port to use"}
        }}});
        let (kind, questions) =
            classify_request("elicitation/create", &params, AcpFlavor::Antigravity);
        assert_eq!(kind, RequestKind::McpElicitationApproval);
        assert_eq!(questions[0].header, "Question 1");
        assert_eq!(questions[0].question, "Which database?");
        assert_eq!(questions[1].header, "Port");
        let (_, generic) = classify_request("elicitation/create", &params, AcpFlavor::Generic);
        assert_eq!(generic[0].header, "Which database?");
    }
}
