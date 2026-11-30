//! How Antigravity's own tools read in the chat, after T3 Code `7f928416b2`
//! and `e6b4825800`: `call_mcp_tool`, which reaches MCP tools the context
//! budget left out, shows the real server, tool and arguments rather than a
//! command, and the `update_steps` checklist, which agy reports only as tool
//! calls, fills the task list.

use crate::AcpProvider;
use agent_client_protocol::AcpIncoming;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::CanonicalItemType;
use serde_json::{json, Value};

const UPDATE_STEPS_TITLE: &str = "Run update_steps";
/// The sessionUpdate a dropped `update_steps` update becomes; it maps to an
/// ignored event.
const DROPPED_UPDATE: &str = "antigravity_update_steps";

/// `(server, tool, arguments)` of a `call_mcp_tool` call, whose raw input
/// names the server and tool.
fn proxied_mcp_identity(update: &Value) -> Option<(String, String, Value)> {
    let input = update.get("rawInput")?;
    let server = input.get("ServerName")?.as_str()?.trim();
    let tool = input.get("ToolName")?.as_str()?.trim();
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    let arguments = input
        .get("Arguments")
        .filter(|arguments| arguments.is_object())
        .cloned();
    Some((
        server.to_owned(),
        tool.to_owned(),
        arguments.unwrap_or(json!({})),
    ))
}

/// Makes a tool payload of a `call_mcp_tool` call an MCP tool call.
pub(crate) fn normalize_mcp_payload(update: &Value, payload: &mut Value) {
    let Some((server, tool, arguments)) = proxied_mcp_identity(update) else {
        return;
    };
    payload["itemType"] = serde_json::to_value(CanonicalItemType::McpToolCall).unwrap_or_default();
    payload["data"]["server"] = Value::String(server);
    payload["data"]["toolName"] = Value::String(tool);
    payload["data"]["input"] = arguments;
    if let Some(object) = payload["data"].as_object_mut() {
        object.remove("command");
    }
}

/// The plan entries of an `update_steps` call's steps.
fn update_steps(raw_input: Option<&Value>) -> Option<Vec<Value>> {
    let steps = raw_input?.get("steps")?.as_array()?;
    Some(
        steps
            .iter()
            .filter_map(|step| {
                let title = step.get("title")?.as_str()?;
                let status = match step.get("status").and_then(Value::as_str) {
                    Some("done") => "completed",
                    Some(status) => status,
                    None => "pending",
                };
                Some(json!({"content": title, "priority": "medium", "status": status}))
            })
            .collect(),
    )
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Turns each `update_steps` call carrying steps into a plan update; its
    /// other updates name it by id only and are dropped.
    pub(crate) fn rewrite_update_steps(&mut self, incoming: &mut AcpIncoming) {
        if self.config.flavor != crate::AcpFlavor::Antigravity {
            return;
        }
        let AcpIncoming::Notification { params, .. } = incoming else {
            return;
        };
        let session = params
            .get("sessionId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let Some(update) = params.get_mut("update") else {
            return;
        };
        if !matches!(
            update.get("sessionUpdate").and_then(Value::as_str),
            Some("tool_call" | "tool_call_update")
        ) {
            return;
        }
        let Some(id) = update.get("toolCallId").and_then(Value::as_str) else {
            return;
        };
        let key = format!("{session}\u{0}{id}");
        let kind = update.get("kind").and_then(Value::as_str);
        if update.get("title").and_then(Value::as_str) == Some(UPDATE_STEPS_TITLE)
            && matches!(kind, None | Some("other"))
        {
            self.update_steps_calls.insert(key.clone());
        }
        if !self.update_steps_calls.contains(&key) {
            return;
        }
        if matches!(
            update.get("status").and_then(Value::as_str),
            Some("completed" | "failed")
        ) {
            self.update_steps_calls.remove(&key);
        }
        *update = match update_steps(update.get("rawInput")) {
            Some(entries) => json!({"sessionUpdate": "plan", "entries": entries}),
            None => json!({"sessionUpdate": DROPPED_UPDATE}),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn call_mcp_tool_shows_the_real_tool() {
        let update = json!({"kind":"execute","title":"MCP Tool navigate_page","rawInput":{
            "ServerName":"chrome-devtools","ToolName":"navigate_page",
            "Arguments":{"url":"https://example.com"}}});
        let mut payload = json!({"itemType":"command_execution","data":{"command":"x"}});
        normalize_mcp_payload(&update, &mut payload);
        assert_eq!(payload["itemType"], "mcp_tool_call");
        assert_eq!(payload["data"]["server"], "chrome-devtools");
        assert_eq!(payload["data"]["toolName"], "navigate_page");
        assert_eq!(payload["data"]["input"]["url"], "https://example.com");
        assert!(payload["data"].get("command").is_none());
        let mut plain = json!({"itemType":"command_execution","data":{}});
        normalize_mcp_payload(&json!({"rawInput":{"CommandLine":"ls"}}), &mut plain);
        assert_eq!(plain["itemType"], "command_execution");
    }

    #[test]
    fn update_steps_become_plan_entries() {
        let entries = update_steps(Some(&json!({"steps":[
            {"title":"Read","status":"done"},{"title":"Write","status":"in_progress"},
            {"title":"Ship"},{"status":"done"}
        ]})))
        .unwrap();
        assert_eq!(
            entries,
            vec![
                json!({"content":"Read","priority":"medium","status":"completed"}),
                json!({"content":"Write","priority":"medium","status":"in_progress"}),
                json!({"content":"Ship","priority":"medium","status":"pending"}),
            ]
        );
        assert!(update_steps(Some(&json!({}))).is_none());
    }
}
