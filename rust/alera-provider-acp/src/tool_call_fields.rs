//! What the chat reads from an ACP tool call beyond its raw update, after
//! T3 Code: every diff in the call is a file change (`ddd36a53a5`), a
//! command shows its command rather than its title (`9294a9801e`), a call
//! that names only a location shows that file (`541be77b1b`), a web search
//! is told by its title (`d530ef339b`) and a read keeps the file it opened
//! so an image shows (`0240eac9da`).

use alera_provider_protocol::CanonicalItemType;
use serde_json::{json, Map, Value};

/// The largest text a diff is computed over; bigger edits show no patch.
const MAX_DIFF_INPUT_BYTES: usize = 512 * 1024;
const PATH_KEYS: &[&str] = &["path", "file_path", "filePath", "absolute_path"];

pub(crate) fn kind(update: &Value) -> Option<&str> {
    update.get("kind").and_then(Value::as_str)
}

/// Whether the call is a web search: Grok and others send it as `fetch` or
/// `search` with a title that says so.
pub(crate) fn is_web_search(update: &Value) -> bool {
    if !matches!(kind(update), Some("fetch" | "search" | "other") | None) {
        return false;
    }
    let title = update
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let name = title.strip_prefix("running ").unwrap_or(&title);
    name.starts_with("web search")
        || name.starts_with("search the web")
        || matches!(name, "web_search" | "search_web" | "websearch")
}

pub(crate) fn item_type(update: &Value, is_mcp: bool) -> CanonicalItemType {
    if is_mcp {
        return CanonicalItemType::McpToolCall;
    }
    if is_web_search(update) {
        return CanonicalItemType::WebSearch;
    }
    match kind(update) {
        Some("execute" | "command") => CanonicalItemType::CommandExecution,
        Some("edit" | "delete" | "move") => CanonicalItemType::FileChange,
        _ if !changes(update).is_empty() => CanonicalItemType::FileChange,
        _ => CanonicalItemType::DynamicToolCall,
    }
}

/// The call's data with the fields the chat reads.
pub(crate) fn data(update: &Value) -> Value {
    let mut data = update.as_object().cloned().unwrap_or_default();
    let changes = changes(update);
    if !changes.is_empty() {
        data.insert("changes".into(), Value::Array(changes));
    }
    if matches!(kind(update), Some("execute" | "command")) {
        // Antigravity names its command line `CommandLine`.
        let command = raw_input(update).and_then(|input| {
            ["command", "CommandLine", "commandLine", "command_line"]
                .iter()
                .find_map(|key| input.get(*key).filter(|value| value.is_string()))
        });
        if let Some(command) = command {
            data.entry("command").or_insert_with(|| command.clone());
        }
    }
    if is_web_search(update) {
        if let Some(query) = query(update) {
            data.entry("query").or_insert(Value::String(query));
        }
    }
    if matches!(kind(update), Some("read" | "search")) && !data.contains_key("name") {
        data.entry("toolName")
            .or_insert_with(|| Value::from(kind(update).unwrap_or_default()));
    }
    if kind(update) == Some("read") && !has_path(raw_input(update)) {
        if let Some(path) = location(update) {
            data.insert("input".into(), json!({"path": path}));
        }
    }
    Value::Object(data)
}

/// The text shown under the call's title: its own detail, else the file
/// the update names.
pub(crate) fn detail(update: &Value) -> Option<String> {
    update
        .get("content")
        .and_then(Value::as_str)
        .or_else(|| update.get("detail").and_then(Value::as_str))
        .map(str::to_owned)
        .or_else(|| location(update).map(str::to_owned))
}

fn raw_input(update: &Value) -> Option<&Map<String, Value>> {
    update.get("rawInput").and_then(Value::as_object)
}

fn has_path(input: Option<&Map<String, Value>>) -> bool {
    input.is_some_and(|input| PATH_KEYS.iter().any(|key| input.contains_key(*key)))
}

fn location(update: &Value) -> Option<&str> {
    update
        .get("locations")?
        .as_array()?
        .iter()
        .find_map(|location| location.get("path").and_then(Value::as_str))
        .filter(|path| !path.trim().is_empty() && !path.contains(['\r', '\n']))
}

fn query(update: &Value) -> Option<String> {
    let input = raw_input(update)?;
    ["query", "search_query", "q"]
        .iter()
        .find_map(|key| input.get(*key).and_then(Value::as_str))
        .map(str::trim)
        .filter(|query| !query.is_empty())
        .map(str::to_owned)
}

/// One file change for each `diff` content block of the call, and for each
/// file an ACP v2 diff's `changes` names.
fn changes(update: &Value) -> Vec<Value> {
    let diffs = update
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("diff"));
    let mut changes = Vec::new();
    for block in diffs {
        match block.get("changes").and_then(Value::as_array) {
            Some(listed) => changes.extend(v2_changes(block, listed)),
            None => changes.extend(v1_change(update, block)),
        }
    }
    changes
}

/// A patch the agent marked `omitted` (too large) or `snippet` (no known
/// line) shows no diff, as in T3 Code.
fn unpreviewable(block: &Value) -> bool {
    matches!(
        block.pointer("/patch/format").and_then(Value::as_str),
        Some("omitted" | "snippet")
    )
}

/// An ACP v2 diff: the files it changes, with its patch when it names one
/// file. A bare `git_patch` hunk gets the file's headers.
fn v2_changes(block: &Value, listed: &[Value]) -> Vec<Value> {
    let patch = block
        .pointer("/patch/text")
        .and_then(Value::as_str)
        .filter(|_| listed.len() == 1 && !unpreviewable(block));
    let git = block.pointer("/patch/format").and_then(Value::as_str) == Some("git_patch");
    listed
        .iter()
        .filter_map(|change| {
            let path = change.get("path").and_then(Value::as_str)?;
            let operation = change.get("operation").and_then(Value::as_str);
            let kind = match operation {
                Some("add" | "create") => "add",
                Some("delete" | "remove") => "delete",
                _ => "update",
            };
            let mut entry = json!({"path": path, "kind": kind});
            if let Some(text) = patch {
                let hunk = text.trim_start();
                entry["diff"] = Value::String(if git && hunk.starts_with("@@ ") {
                    let old_path = change
                        .get("oldPath")
                        .and_then(Value::as_str)
                        .unwrap_or(path);
                    let before = if kind == "add" {
                        "/dev/null".into()
                    } else {
                        format!("a/{old_path}")
                    };
                    let after = if kind == "delete" {
                        "/dev/null".into()
                    } else {
                        format!("b/{path}")
                    };
                    format!("diff --git a/{old_path} b/{path}\n--- {before}\n+++ {after}\n{hunk}")
                } else {
                    text.to_owned()
                });
            }
            Some(entry)
        })
        .collect()
}

fn v1_change(update: &Value, block: &Value) -> Option<Value> {
    let path = block.get("path").and_then(Value::as_str)?;
    let old = block.get("oldText").and_then(Value::as_str);
    let new = block
        .get("newText")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let kind = match (
        old,
        new.is_empty(),
        update.get("kind").and_then(Value::as_str),
    ) {
        (_, true, Some("delete")) => "delete",
        (None, _, _) => "add",
        _ => "update",
    };
    let mut change = json!({"path": path, "kind": kind});
    if !unpreviewable(block) {
        if let Some(diff) = unified_diff(path, old.unwrap_or_default(), new) {
            change["diff"] = Value::String(diff);
        }
    }
    Some(change)
}

fn unified_diff(path: &str, old: &str, new: &str) -> Option<String> {
    if old.len() + new.len() > MAX_DIFF_INPUT_BYTES {
        return None;
    }
    let diff = similar::TextDiff::from_lines(old, new);
    let text = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{path}"), &format!("b/{path}"))
        .to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_diff_is_a_change() {
        let update = json!({"kind":"edit","content":[
            {"type":"diff","path":"/w/a.rs","oldText":"a\nb\n","newText":"a\nc\n"},
            {"type":"content","content":{"type":"text","text":"done"}},
            {"type":"diff","path":"/w/new.rs","newText":"x\n"},
        ]});
        let data = data(&update);
        let changes = data["changes"].as_array().unwrap();
        assert_eq!(changes.len(), 2);
        assert_eq!(changes[0]["kind"], "update");
        assert!(changes[0]["diff"].as_str().unwrap().contains("-b\n+c\n"));
        assert_eq!(changes[1]["kind"], "add");
        assert_eq!(
            item_type(&json!({"content":update["content"]}), false),
            CanonicalItemType::FileChange
        );
    }

    #[test]
    fn v2_diffs_name_their_files_and_patch() {
        let update = json!({"kind":"edit","content":[
            {"type":"diff","changes":[{"operation":"add","path":"/w/a.txt"}],"patch":{"format":"git_patch","text":"@@ -0,0 +1 @@\n+a\n"}},
            {"type":"diff","changes":[{"operation":"update","path":"/w/b.txt"},{"operation":"delete","path":"/w/c.txt"}],"patch":{"format":"git_patch","text":"P"}},
            {"type":"diff","changes":[{"operation":"update","path":"/w/d.txt"}],"patch":{"format":"omitted"}},
            {"type":"diff","path":"/w/e.txt","oldText":"x","newText":"y","patch":{"format":"snippet"}},
        ]});
        let changes = data(&update)["changes"].as_array().unwrap().clone();
        assert_eq!(changes.len(), 5);
        assert_eq!(changes[0]["kind"], "add");
        assert_eq!(
            changes[0]["diff"],
            "diff --git a//w/a.txt b//w/a.txt\n--- /dev/null\n+++ b//w/a.txt\n@@ -0,0 +1 @@\n+a\n"
        );
        assert!(
            changes[1].get("diff").is_none(),
            "a patch over two files is not split"
        );
        assert_eq!(changes[2]["kind"], "delete");
        assert!(changes[3].get("diff").is_none());
        assert!(
            changes[4].get("diff").is_none(),
            "a snippet has no known line"
        );
    }

    #[test]
    fn commands_reads_and_searches_name_what_they_touch() {
        let command =
            data(&json!({"kind":"execute","title":"Terminal","rawInput":{"command":"ls -la"}}));
        assert_eq!(command["command"], "ls -la");
        let read = json!({"kind":"read","title":"Read","locations":[{"path":"/w/shot.png"}]});
        assert_eq!(data(&read)["input"], json!({"path":"/w/shot.png"}));
        assert_eq!(data(&read)["toolName"], "read");
        assert_eq!(detail(&read).as_deref(), Some("/w/shot.png"));
        let search = json!({"kind":"fetch","title":"Web search","rawInput":{"query":"acp"}});
        assert_eq!(item_type(&search, false), CanonicalItemType::WebSearch);
        assert_eq!(data(&search)["query"], "acp");
        assert_eq!(
            item_type(&json!({"kind":"search","title":"grep foo"}), false),
            CanonicalItemType::DynamicToolCall
        );
        assert_eq!(
            item_type(&json!({"kind":"execute","title":"web search"}), false),
            CanonicalItemType::CommandExecution
        );
    }
}
