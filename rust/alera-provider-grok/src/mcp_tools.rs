//! Grok MCP calls as MCP tool items, after T3 Code `3c9a54979a`: Grok calls
//! MCP tools through its `use_tool` built-in as `<server>__<tool>` and wraps
//! results as `{type: "MCP", output: {OkayOutput} | {Error}}`, so the chat
//! would otherwise show a generic `use_tool` call without its result.

use alera_provider_protocol::{CanonicalItemType, EventKind, ProviderEvent};
use serde_json::{json, Value};

pub(crate) fn normalize_mcp_tool(event: &mut ProviderEvent) {
    if !matches!(
        event.kind,
        EventKind::ItemStarted | EventKind::ItemUpdated | EventKind::ItemCompleted
    ) {
        return;
    }
    let Some(data) = event.payload.get("data") else {
        return;
    };
    let identity = use_tool_identity(data);
    let result = mcp_result(data);
    if identity.is_none() && result.is_none() {
        return;
    }
    if let Some((server, tool, arguments)) = identity {
        event.payload["itemType"] =
            serde_json::to_value(CanonicalItemType::McpToolCall).unwrap_or(Value::Null);
        event.payload["data"]["server"] = Value::String(server);
        event.payload["data"]["toolName"] = Value::String(tool);
        event.payload["data"]["input"] = arguments;
    }
    if let Some(result) = result {
        event.payload["data"]["result"] = result;
    }
}

/// `(server, tool, arguments)` of a `use_tool` call.
fn use_tool_identity(data: &Value) -> Option<(String, String, Value)> {
    let tool = data
        .pointer("/_meta/x.ai~1tool/name")
        .and_then(Value::as_str);
    if tool != Some("use_tool") {
        return None;
    }
    let input = data.get("rawInput")?;
    let name = input.get("tool_name")?.as_str()?.trim();
    let (server, tool) = name.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    let arguments = input
        .get("tool_input")
        .filter(|arguments| arguments.is_object())
        .cloned()
        .unwrap_or_else(|| json!({}));
    Some((server.to_owned(), tool.to_owned(), arguments))
}

fn mcp_result(data: &Value) -> Option<Value> {
    let output = data.get("rawOutput")?;
    if output.get("type").and_then(Value::as_str) != Some("MCP") {
        return None;
    }
    let output = output.get("output")?;
    if let Some(error) = output.get("Error").and_then(Value::as_str) {
        return Some(json!({"isError": true, "content": [{"type": "text", "text": error}]}));
    }
    let text = output.get("OkayOutput")?.as_str()?;
    Some(json!({"content": [{"type": "text", "text": text}]}))
}

#[cfg(test)]
mod tests {
    use super::normalize_mcp_tool;
    use alera_provider_protocol::{EventKind, ProviderEvent, ProviderKind};
    use serde_json::json;

    fn item(data: serde_json::Value) -> ProviderEvent {
        ProviderEvent::new(
            ProviderKind::Other("grok".into()),
            "grok",
            "thread",
            EventKind::ItemCompleted,
            json!({"itemType":"dynamic_tool_call","data":data}),
            None,
        )
    }

    #[test]
    fn use_tool_calls_name_their_server_tool_arguments_and_result() {
        let mut event = item(json!({
            "_meta": {"x.ai/tool": {"name": "use_tool"}},
            "rawInput": {"tool_name": "github__search_issues", "tool_input": {"q": "bug"}},
            "rawOutput": {"type": "MCP", "output": {"OkayOutput": "3 issues"}},
        }));
        normalize_mcp_tool(&mut event);
        assert_eq!(event.payload["itemType"], "mcp_tool_call");
        assert_eq!(event.payload["data"]["server"], "github");
        assert_eq!(event.payload["data"]["toolName"], "search_issues");
        assert_eq!(event.payload["data"]["input"], json!({"q": "bug"}));
        assert_eq!(
            event.payload["data"]["result"]["content"][0]["text"],
            "3 issues"
        );

        let mut failed = item(json!({
            "rawOutput": {"type": "MCP", "output": {"Error": "denied"}},
        }));
        normalize_mcp_tool(&mut failed);
        assert_eq!(failed.payload["itemType"], "dynamic_tool_call");
        assert_eq!(failed.payload["data"]["result"]["isError"], true);

        let mut plain = item(json!({
            "_meta": {"x.ai/tool": {"name": "use_tool"}},
            "rawInput": {"tool_name": "no_separator"},
        }));
        normalize_mcp_tool(&mut plain);
        assert_eq!(plain.payload["itemType"], "dynamic_tool_call");
    }
}
