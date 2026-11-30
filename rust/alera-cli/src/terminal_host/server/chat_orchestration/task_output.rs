//! Typed task results. `delegate` and `send` with `expectReply` take an
//! `outputSchema`; the brief tells the child to call `chat_submit_output`,
//! and `submitOutput` validates the value before the store keeps it on the
//! task. A send that asks for one is queued, never steered: the result
//! belongs to one whole turn.

use alera_core::runtime::{
    CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES, CHAT_ORCHESTRATION_OUTPUT_SCHEMA_MAX_CHARS,
};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::authorization::OrchestrationCaller;
use super::service::ChatOrchestrationService;

/// What a rejection may quote of the validator's findings.
const REJECTION_DETAIL_MAX_CHARS: usize = 2_000;
const REJECTION_CODE: &str = "output_rejected";

fn rejected(message: impl Into<String>) -> HostError {
    HostError::conflict(REJECTION_CODE, message, json!({}))
}

/// The `outputSchema` of a `delegate` or `send`: a JSON Schema object of at
/// most 32,000 characters that compiles. `null` is the same as leaving it out.
pub(super) fn parse_output_schema(payload: &Value) -> HostResult<Option<Value>> {
    let schema = match payload.get("outputSchema") {
        None | Some(Value::Null) => return Ok(None),
        Some(schema @ Value::Object(_)) => schema,
        Some(_) => {
            return Err(HostError::format(
                "outputSchema must be a JSON Schema object",
            ))
        }
    };
    if schema.to_string().chars().count() > CHAT_ORCHESTRATION_OUTPUT_SCHEMA_MAX_CHARS {
        return Err(HostError::format(format!(
            "outputSchema is larger than {CHAT_ORCHESTRATION_OUTPUT_SCHEMA_MAX_CHARS} characters"
        )));
    }
    jsonschema::validator_for(schema).map_err(|error| {
        HostError::format(format!(
            "outputSchema is not a usable JSON Schema: {}",
            bounded(&error.to_string())
        ))
    })?;
    Ok(Some(schema.clone()))
}

/// The text the child receives: the brief, then how to hand the result back.
pub(super) fn brief_text(brief: &str, schema: Option<&Value>) -> String {
    let Some(schema) = schema else {
        return brief.to_owned();
    };
    format!(
        "{brief}\n\nA program reads the result of this task, not a person. When the work is \
         done, call the chat_submit_output tool of the alera MCP server once with json set to \
         JSON text matching this JSON Schema:\n{schema}\nIf you could not finish, still submit, \
         with the fields that say so. A rejected submission names what did not fit: correct it \
         and submit again."
    )
}

fn bounded(text: &str) -> String {
    match text.char_indices().nth(REJECTION_DETAIL_MAX_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text.to_owned(),
    }
}

/// The submitted value when it parses and matches `schema`; otherwise what
/// did not fit, for the child that wrote it.
pub(super) fn check_output(schema: &Value, json: &str) -> Result<Value, String> {
    if json.len() > CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES {
        return Err(format!(
            "json is larger than {CHAT_ORCHESTRATION_OUTPUT_MAX_BYTES} bytes."
        ));
    }
    let value: Value =
        serde_json::from_str(json).map_err(|_| "json is not valid JSON text.".to_owned())?;
    let validator = jsonschema::validator_for(schema)
        .map_err(|_| "The output schema is not a usable JSON Schema.".to_owned())?;
    let problems = validator
        .iter_errors(&value)
        .map(|error| {
            let path = error.instance_path().to_string();
            let at = if path.is_empty() { "/" } else { path.as_str() };
            format!("- at {at}: {error}")
        })
        .collect::<Vec<_>>();
    if problems.is_empty() {
        Ok(value)
    } else {
        Err(bounded(&format!(
            "The result does not match the schema.\n{}",
            problems.join("\n")
        )))
    }
}

impl ChatOrchestrationService {
    /// Stores the bound chat's result on the task that asked it for one: its
    /// open task, else the newest completed one still owing it.
    pub(super) async fn submit_output(
        &self,
        json: &str,
        caller: &OrchestrationCaller,
    ) -> HostResult<Value> {
        let Some(bound) = &caller.bound else {
            return Err(HostError::conflict(
                "unsupported",
                "Invalid request: only an agent bound to a chat submits its task's output.",
                json!({}),
            ));
        };
        let task = self
            .store
            .chat_orchestration_output_task(&bound.chat_id)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| {
                rejected("This turn was not asked for a result. Reply in your message instead.")
            })?;
        let schema = task
            .output_schema()
            .ok_or_else(|| HostError::state("task lost its output schema"))?;
        let value = check_output(schema, json).map_err(rejected)?;
        let task = self
            .store
            .submit_chat_orchestration_output(&task.task_id, &value)
            .await
            .map_err(|error| HostError::state(error.to_string()))?
            .ok_or_else(|| {
                rejected(format!(
                    "Task {} is {} and takes no result.",
                    task.task_id,
                    task.status.as_str()
                ))
            })?;
        self.emit_change(&task).await;
        Ok(json!({"taskId": task.task_id, "accepted": true}))
    }
}

#[cfg(test)]
#[path = "task_output_tests.rs"]
mod tests;
