//! A child transcript's tool call as an ACP `tool_call` update, after T3
//! Code's `transcriptToolCallToAcpState`: agy's tool names become ACP kinds
//! (read, edit, execute, search, fetch), their arguments the fields the chat
//! reads, and the result step that follows the call its status and output.
//! Text is bounded as `sanitizeAntigravityToolPayload` bounds it.

use crate::child_transcript::{is_running, Step};
use serde_json::{json, Map, Value};

const TOOL_OUTPUT_CAP: usize = 8_000;
const TOOL_TEXT_LIMIT: usize = 8_000;
const PAYLOAD_TEXT_BUDGET: usize = 64_000;
const PAYLOAD_NODES: usize = 512;
const TRUNCATED: &str = "[Earlier output truncated]\n\n";

const READ_TOOLS: &[&str] = &[
    "read_file",
    "view_file",
    "view_file_outline",
    "view_code_item",
    "list_dir",
];
const EDIT_TOOLS: &[&str] = &[
    "edit_file",
    "write_file",
    "write_to_file",
    "replace_file_content",
    "multi_replace_file_content",
];
const EXECUTE_TOOLS: &[&str] = &["run_command", "bash", "shell"];
const FILE_SEARCH_TOOLS: &[&str] = &["grep_search", "find_by_name", "glob", "ripgrep"];
const WEB_SEARCH_TOOLS: &[&str] = &["search_web", "web_search"];
const WEB_FETCH_TOOLS: &[&str] = &["read_url_content", "fetch_url"];

/// Keeps the end of a long text, as agy's own output tail matters most.
pub(crate) fn bound(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count - limit).collect();
    format!("{TRUNCATED}{tail}")
}

struct Budget {
    nodes: usize,
    text: usize,
}

fn sanitize(value: &Value, budget: &mut Budget, depth: usize) -> Option<Value> {
    if depth > 12 || budget.nodes == 0 {
        return None;
    }
    budget.nodes -= 1;
    match value {
        Value::String(text) => {
            if text.to_ascii_lowercase().starts_with("data:image/") || budget.text == 0 {
                return None;
            }
            let text = bound(text, TOOL_TEXT_LIMIT.min(budget.text));
            budget.text = budget.text.saturating_sub(text.chars().count());
            Some(Value::String(text))
        }
        Value::Array(entries) => Some(Value::Array(
            entries
                .iter()
                .filter_map(|entry| sanitize(entry, budget, depth + 1))
                .collect(),
        )),
        Value::Object(entries) => {
            let mut out = Map::new();
            for (key, entry) in entries {
                if let Some(entry) = sanitize(entry, budget, depth + 1) {
                    out.insert(key.clone(), entry);
                }
            }
            Some(Value::Object(out))
        }
        other => Some(other.clone()),
    }
}

/// The runtime records each argument value as JSON text.
pub(crate) fn tool_arguments(args: &Value) -> Value {
    match args {
        Value::Object(entries) => Value::Object(
            entries
                .iter()
                .map(|(key, value)| {
                    let decoded = value
                        .as_str()
                        .and_then(|text| serde_json::from_str(text).ok())
                        .unwrap_or_else(|| value.clone());
                    (key.clone(), decoded)
                })
                .collect(),
        ),
        Value::Null => json!({}),
        other => other.clone(),
    }
}

/// Drops agy's repeated `Created At:` / `Completed At:` header lines.
pub(crate) fn clean_result(content: Option<&str>) -> Option<String> {
    let content = content?;
    let lines: Vec<&str> = content.lines().collect();
    let skip = lines
        .iter()
        .take_while(|line| line.starts_with("Created At:") || line.starts_with("Completed At:"))
        .count();
    let cleaned = lines[skip..].join("\n").trim().to_owned();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn first_text(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        input
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    })
}

fn raw_text(input: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str).map(str::to_owned))
}

/// `(ACP status, interrupted)` from the result step that follows a call.
fn status(result: Option<&Step>, finalize: bool) -> (&'static str, bool) {
    let unfinished = if finalize {
        ("failed", true)
    } else {
        ("in_progress", false)
    };
    let Some(result) = result else {
        return unfinished;
    };
    let normalized = result
        .status
        .as_deref()
        .map(|s| s.trim().to_ascii_uppercase());
    match normalized.as_deref() {
        Some("ERROR" | "FAILED" | "CANCELED" | "CANCELLED") => ("failed", false),
        _ if is_running(result.status.as_deref()) => unfinished,
        _ => ("completed", false),
    }
}

/// Sets a normalized field on the call's input, when the input is an object.
fn set_input(update: &mut Value, key: &str, value: &str) {
    if let Some(input) = update.get_mut("rawInput").and_then(Value::as_object_mut) {
        input.insert(key.to_owned(), Value::String(value.to_owned()));
    }
}

/// The ACP `tool_call` update for call `name` with `args`, settled by the
/// `result` step when there is one.
pub(crate) fn tool_update(
    id: &str,
    name: &str,
    args: &Value,
    result: Option<&Step>,
    finalize: bool,
) -> Value {
    let input = tool_arguments(args);
    let (status, interrupted) = status(result, finalize);
    let error = result
        .and_then(|r| r.error.as_deref())
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(str::to_owned);
    let content = clean_result(result.and_then(|r| r.content.as_deref()));
    let output = if status == "failed" {
        error.clone().or(content)
    } else {
        content.or(error)
    }
    .map(|text| bound(&text, TOOL_OUTPUT_CAP));
    let mut budget = Budget {
        nodes: PAYLOAD_NODES,
        text: PAYLOAD_TEXT_BUDGET,
    };
    let sanitized = sanitize(&input, &mut budget, 0).unwrap_or_else(|| json!({}));
    let summary = first_text(&input, &["toolSummary"]);
    let name = name.trim();
    let lower = name.to_ascii_lowercase();
    let mut update = json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "status": status,
        "rawInput": sanitized,
    });
    if let Some(output) = output {
        update["rawOutput"] = Value::String(output);
    }
    if interrupted {
        update["_meta"] = json!({"interrupted": true});
    }
    let set_path = |update: &mut Value, path: Option<String>, summary: &Option<String>| match path {
        Some(path) => update["locations"] = json!([{"path": path}]),
        None => update["title"] = json!(summary.clone().unwrap_or_else(|| name.to_owned())),
    };
    let is = |names: &[&str]| names.contains(&lower.as_str());
    if is(READ_TOOLS) {
        update["kind"] = json!("read");
        let path = first_text(
            &input,
            &[
                "Path",
                "AbsolutePath",
                "File",
                "DirectoryPath",
                "path",
                "file_path",
                "filePath",
            ],
        );
        set_path(&mut update, path, &summary);
    } else if is(EDIT_TOOLS) {
        update["kind"] = json!("edit");
        let path = first_text(
            &input,
            &[
                "Path",
                "TargetFile",
                "AbsolutePath",
                "path",
                "file_path",
                "filePath",
            ],
        );
        let old = raw_text(&input, &["Target", "TargetContent", "old_str", "oldText"]);
        let new = raw_text(
            &input,
            &[
                "Replacement",
                "ReplacementContent",
                "Content",
                "CodeContent",
                "new_str",
                "newText",
            ],
        );
        if let (Some(path), Some(new)) = (&path, new) {
            let mut diff =
                json!({"type": "diff", "path": path, "newText": bound(&new, TOOL_OUTPUT_CAP)});
            if let Some(old) = old {
                diff["oldText"] = json!(bound(&old, TOOL_OUTPUT_CAP));
            }
            update["content"] = json!([diff]);
        }
        set_path(&mut update, path, &summary);
    } else if is(EXECUTE_TOOLS) {
        update["kind"] = json!("execute");
        let command = first_text(
            &input,
            &["CommandLine", "command_line", "commandLine", "command"],
        );
        let cwd = first_text(
            &input,
            &[
                "Cwd",
                "WorkingDirectory",
                "working_dir",
                "workingDir",
                "cwd",
            ],
        );
        update["title"] = json!(summary
            .clone()
            .or(command.clone())
            .unwrap_or_else(|| name.to_owned()));
        if let Some(command) = command {
            update["command"] = json!(command);
        }
        if let Some(cwd) = cwd {
            update["cwd"] = json!(cwd);
        }
    } else if is(FILE_SEARCH_TOOLS) {
        update["kind"] = json!("search");
        let query = first_text(&input, &["Query", "Pattern", "query", "pattern"]);
        let path = first_text(
            &input,
            &[
                "SearchPath",
                "SearchDirectory",
                "DirectoryPath",
                "path",
                "Path",
            ],
        );
        if let Some(query) = query {
            set_input(&mut update, "query", &query);
            set_input(&mut update, "pattern", &query);
        }
        if let Some(path) = path {
            set_input(&mut update, "path", &path);
            update["locations"] = json!([{"path": path}]);
        }
        if let Some(summary) = &summary {
            update["title"] = json!(summary);
        }
    } else if is(WEB_SEARCH_TOOLS) {
        update["kind"] = json!("search");
        update["title"] = json!("Web search");
        if let Some(query) = first_text(&input, &["query", "Query", "search_query", "q"]) {
            set_input(&mut update, "query", &query);
        }
    } else if is(WEB_FETCH_TOOLS) {
        update["kind"] = json!("fetch");
        update["title"] = json!(summary.clone().unwrap_or_else(|| name.to_owned()));
        if let Some(url) = first_text(&input, &["Url", "url", "URL"]) {
            update["locations"] = json!([{"path": url}]);
        }
    } else {
        update["kind"] = json!("other");
        let title = if name.starts_with("mcp_") {
            format!("Run {name}")
        } else {
            summary.clone().unwrap_or_else(|| name.to_owned())
        };
        update["title"] = json!(title);
    }
    update
}
