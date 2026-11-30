//! The `@juicesharp/rpiv-ask-user-question` extension asks a single-select
//! question over RPC as a select of `N. label — description` lines plus a
//! trailing "Type something." line. As T3 Code a6f7981abb does, the question
//! is rebuilt from the tool call's arguments; each option answers with its
//! original line, which the extension maps back to that option. The
//! extension misreads typed text sent as a select value, so a custom answer
//! picks the trailing line and answers the input dialog that follows.

use crate::provider::{PendingUiRequest, PiProvider};
use crate::rpc;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{ProviderError, UserInputOption, UserInputQuestion};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CustomAnswerRoute {
    option_lines: Vec<String>,
    sentinel: String,
    follow_up_prefix: String,
}

/// Custom answers waiting for their follow-up input, by title prefix. The
/// extension asks each follow-up right after its own select is answered.
#[derive(Debug, Default)]
pub(crate) struct FollowUps(HashMap<String, VecDeque<String>>);

impl FollowUps {
    /// The select value that answers [route] with [value]: an option line
    /// as is, or the trailing line, queueing the typed text for the input.
    pub(crate) fn select_value(&mut self, route: &CustomAnswerRoute, value: &str) -> String {
        if value.trim().is_empty() || route.option_lines.iter().any(|line| line == value) {
            return value.to_owned();
        }
        self.0
            .entry(route.follow_up_prefix.clone())
            .or_default()
            .push_back(value.to_owned());
        route.sentinel.clone()
    }

    /// The queued answer for [message] when it is a follow-up input: the
    /// extension's has an empty placeholder, its multi-select input none.
    pub(crate) fn answer_for(&mut self, message: &Value) -> Option<String> {
        if message.get("method").and_then(Value::as_str) != Some("input")
            || message.get("placeholder").and_then(Value::as_str) != Some("")
        {
            return None;
        }
        let title = message.get("title").and_then(Value::as_str)?;
        let prefix = self
            .0
            .keys()
            .filter(|prefix| title.starts_with(prefix.as_str()))
            .max_by_key(|prefix| prefix.len())?
            .clone();
        let queued = self.0.get_mut(&prefix)?;
        let value = queued.pop_front().unwrap_or_default();
        if queued.is_empty() {
            self.0.remove(&prefix);
        }
        Some(value)
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }
}

impl<T: JsonTransport> PiProvider<T> {
    /// [payload] with a custom answer to an ask_user_question select routed
    /// through its trailing line.
    pub(crate) fn route_custom_answer(
        &mut self,
        pending: &PendingUiRequest,
        mut payload: Value,
    ) -> Value {
        if let (Some(route), Some(value)) = (
            pending.custom_answer_route.as_ref(),
            payload.get("value").and_then(Value::as_str),
        ) {
            payload["value"] = Value::String(self.follow_ups.select_value(route, value));
        }
        payload
    }

    /// Answers [message] when it is the follow-up input of a routed custom
    /// answer; it opens no request of its own.
    pub(crate) async fn answer_follow_up(
        &mut self,
        message: &Value,
    ) -> Result<bool, ProviderError> {
        let Some(id) = message.get("id").cloned() else {
            return Ok(false);
        };
        let Some(value) = self.follow_ups.answer_for(message) else {
            return Ok(false);
        };
        let fields = [
            ("id".to_owned(), id),
            ("value".to_owned(), Value::String(value)),
        ];
        self.transport
            .send(rpc::fire_and_forget("extension_ui_response", fields))
            .await?;
        Ok(true)
    }
}

/// A field as the extension normalizes it: `\r\n` and lone `\r` removed.
fn field(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(|text| text.replace("\r\n", "\n").replace('\r', ""))
}

/// A JavaScript template's rendering of a field, `undefined` when absent.
fn rendered(value: &Value, key: &str) -> String {
    field(value, key).unwrap_or_else(|| "undefined".into())
}

fn option_line(option: &Value, index: usize) -> String {
    format!(
        "{}. {} — {}",
        index + 1,
        rendered(option, "label"),
        rendered(option, "description")
    )
}

/// The extension folds option previews into the select title.
fn preview_block(options: &[Value]) -> String {
    let blocks: Vec<String> = options
        .iter()
        .enumerate()
        .filter_map(|(index, option)| {
            let preview = field(option, "preview").filter(|preview| !preview.is_empty())?;
            // JavaScript slices the first 600 UTF-16 units.
            let units: Vec<u16> = preview.encode_utf16().take(600).collect();
            let preview = String::from_utf16_lossy(&units);
            Some(format!(
                "--- {}. {} preview ---\n{preview}",
                index + 1,
                rendered(option, "label")
            ))
        })
        .collect();
    if blocks.is_empty() {
        String::new()
    } else {
        format!("\n\n{}", blocks.join("\n\n"))
    }
}

/// Some models JSON-encode nested arguments; the extension decodes them.
fn decoded(value: &Value, shape: fn(&Value) -> bool) -> Value {
    match value {
        Value::String(text) => serde_json::from_str::<Value>(text)
            .ok()
            .filter(shape)
            .unwrap_or_else(|| value.clone()),
        _ => value.clone(),
    }
}

/// The structured question for an ask_user_question select, if [message]
/// is one of the questions a running tool call asked.
pub(crate) fn single_select_question<'a>(
    question_id: &str,
    message: &Value,
    tool_args: impl IntoIterator<Item = &'a Value>,
) -> Option<(UserInputQuestion, CustomAnswerRoute)> {
    let title = message
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("select");
    let lines: Vec<&str> = message
        .get("options")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let (sentinel, option_lines) = lines.split_last().filter(|_| lines.len() >= 2)?;
    for args in tool_args {
        let questions = decoded(args.get("questions")?, Value::is_array);
        for entry in questions.as_array().into_iter().flatten() {
            let question = decoded(entry, Value::is_object);
            let Some(text) = field(&question, "question").filter(|text| !text.trim().is_empty())
            else {
                continue;
            };
            if question.get("multiSelect") == Some(&Value::Bool(true)) {
                continue;
            }
            let header = field(&question, "header");
            let prefix = header
                .as_ref()
                .filter(|header| !header.is_empty())
                .map(|header| format!("[{header}] "))
                .unwrap_or_default();
            if !title.starts_with(&format!("{prefix}{text}")) {
                continue;
            }
            let Some(options) = question
                .get("options")
                .map(|options| decoded(options, Value::is_array))
                .and_then(|options| options.as_array().cloned())
                .filter(|options| options.len() == option_lines.len())
            else {
                continue;
            };
            let options: Vec<Value> = options
                .iter()
                .map(|option| decoded(option, Value::is_object))
                .collect();
            let body = format!("{text}{}", preview_block(&options));
            if title != format!("{prefix}{body}") {
                continue;
            }
            if !options
                .iter()
                .enumerate()
                .all(|(index, option)| option_lines[index] == option_line(option, index))
            {
                continue;
            }
            let choices = options
                .iter()
                .enumerate()
                .map(|(index, option)| {
                    let label = field(option, "label")
                        .map(|label| label.trim().to_owned())
                        .filter(|label| !label.is_empty())
                        .unwrap_or_else(|| format!("Option {}", index + 1));
                    let description = field(option, "description")
                        .map(|description| description.trim().to_owned())
                        .filter(|description| !description.is_empty())
                        .unwrap_or_else(|| label.clone());
                    UserInputOption {
                        label,
                        description,
                        value: Some(option_line(option, index)),
                    }
                })
                .collect();
            let structured = UserInputQuestion {
                id: question_id.to_owned(),
                header: header
                    .map(|header| header.trim().to_owned())
                    .filter(|header| !header.is_empty())
                    .unwrap_or_else(|| "Question".into()),
                question: body.trim().to_owned(),
                options: choices,
                allow_custom_answer: Some(true),
                initial_answer: None,
                multi_select: false,
                required: None,
            };
            let option_lines: Vec<String> =
                option_lines.iter().map(|line| (*line).to_owned()).collect();
            // The follow-up repeats the option lines; only its trailing
            // instruction is localized.
            let route = CustomAnswerRoute {
                follow_up_prefix: format!("{prefix}{text}\n\n{}\n\n", option_lines.join("\n")),
                option_lines,
                sentinel: (*sentinel).to_owned(),
            };
            return Some((structured, route));
        }
    }
    None
}
