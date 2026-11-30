//! Antigravity sub-agents, after T3 Code `ab8e488e10` and
//! `AntigravityChildWork.ts`'s launch reading: an `invoke_subagent` call, or
//! a native `swarm` call with `action: "add"`, is a sub-agent. Its tool call
//! stays in the timeline, and task events naming that call keep its
//! sub-agent status, role, prompt and final answer current; it ends with the
//! call, and an open one ends with its turn.

use alera_provider_protocol::{EventKind, ProviderEvent};
use serde_json::{json, Value};

const SUBAGENT_TITLES: &[&str] = &[
    "Running start_subagent",
    "Run start_subagent?",
    "Running invoke_subagent",
    "Run invoke_subagent?",
    // agy 1.5 auto-approved calls.
    "Run invoke_subagent",
];
const SWARM_TITLES: &[&str] = &["Running swarm", "Run swarm?", "Run swarm"];
// The tool input is untrusted; a huge `n` must not make a launch per worker.
const MAX_SWARM_LAUNCHES: usize = 64;
const MAX_TEXT: usize = 4_000;

struct Launch {
    role: String,
    prompt: String,
}

fn is_mcp(data: &Value) -> bool {
    data.pointer("/_meta/is_mcp_tool_call") == Some(&Value::Bool(true))
}

/// Whether a tool call starts sub-agents.
fn is_subagent_call(payload: &Value) -> bool {
    let data = &payload["data"];
    if !matches!(
        data.get("kind").and_then(Value::as_str),
        None | Some("other")
    ) || is_mcp(data)
    {
        return false;
    }
    let title = payload
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let swarm_tool = data
        .pointer("/_meta/antigravity/swarm/tool")
        .and_then(Value::as_str);
    if swarm_tool == Some("swarm") || SWARM_TITLES.contains(&title) {
        return data
            .pointer("/rawInput/action")
            .and_then(Value::as_str)
            .is_some_and(|action| action.trim().eq_ignore_ascii_case("add"));
    }
    swarm_tool.is_none() && SUBAGENT_TITLES.contains(&title)
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// The sub-agents an `invoke_subagent` (one flat launch on 1.5, a batch
/// before) or `swarm add` call starts.
fn launches(input: &Value) -> Vec<Launch> {
    let flat = |entry: &Value| {
        Some(Launch {
            role: text(entry, "Role")?,
            prompt: text(entry, "Prompt")?,
        })
    };
    if let Some(batch) = input.get("Subagents").and_then(Value::as_array) {
        return batch.iter().filter_map(flat).collect();
    }
    if let Some(launch) = flat(input) {
        return vec![launch];
    }
    swarm_launches(input)
}

fn swarm_launches(input: &Value) -> Vec<Launch> {
    let name = text(input, "name")
        .map(|name| name.trim().trim_start_matches('@').to_owned())
        .unwrap_or_default();
    let brief = text(input, "brief").unwrap_or_default().trim().to_owned();
    let tasks: Vec<String> = input
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|task| task.trim().to_owned())
        .collect();
    let requested = input
        .get("n")
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n > 0.0)
        .map_or(0, |n| n.trunc() as usize);
    let count = tasks.len().max(requested).clamp(1, MAX_SWARM_LAUNCHES);
    let suffix = text(input, "role")
        .map(|role| role.trim().to_owned())
        .filter(|role| !role.is_empty() && role != "worker")
        .map(|role| format!(" ({role})"))
        .unwrap_or_default();
    (0..count)
        .map(|index| {
            let task = tasks.get(index).map(String::as_str).unwrap_or_default();
            let prompt = match (brief.is_empty(), task.is_empty()) {
                (false, false) => format!("{brief}\n\n{task}"),
                (false, true) => brief.clone(),
                _ => task.to_owned(),
            };
            let role = match (count, name.is_empty()) {
                (1, false) => format!("@{name}{suffix}"),
                (1, true) => format!("Swarm worker{suffix}"),
                (_, false) => format!("@{name}-{}{suffix}", index + 1),
                (_, true) => format!("Swarm worker {}{suffix}", index + 1),
            };
            Launch { role, prompt }
        })
        .collect()
}

/// The `(role, prompt)` of each sub-agent an `invoke_subagent` or
/// `swarm add` input starts.
pub fn antigravity_subagent_launches(input: &Value) -> Vec<(String, String)> {
    launches(input)
        .into_iter()
        .map(|launch| (launch.role, launch.prompt))
        .collect()
}

fn bounded(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

/// The task event that follows a sub-agent call's item event.
pub(crate) fn subagent_task(event: &ProviderEvent) -> Option<ProviderEvent> {
    let kind = match event.kind {
        EventKind::ItemStarted => EventKind::TaskStarted,
        EventKind::ItemUpdated => EventKind::TaskUpdated,
        EventKind::ItemCompleted => EventKind::TaskCompleted,
        _ => return None,
    };
    if !is_subagent_call(&event.payload) {
        return None;
    }
    let call = event.item_id.clone()?;
    let launches = launches(&event.payload["data"]["rawInput"]);
    let (title, prompt) = match launches.as_slice() {
        [] => (None, None),
        [only] => (Some(only.role.clone()), Some(only.prompt.clone())),
        many => (
            Some(
                many.iter()
                    .map(|launch| launch.role.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            Some(
                many.iter()
                    .map(|launch| format!("{}\n{}", launch.role, launch.prompt))
                    .collect::<Vec<_>>()
                    .join("\n\n"),
            ),
        ),
    };
    let status = match event.payload.get("status").and_then(Value::as_str) {
        Some("failed") => "failed",
        Some("declined") => "stopped",
        _ if kind == EventKind::TaskCompleted => "completed",
        _ => "running",
    };
    let summary = event.payload["data"]
        .get("rawOutput")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|output| !output.is_empty())
        .map(bounded);
    let mut payload = json!({
        "taskId": call,
        "description": title.as_deref().map(bounded),
        "prompt": prompt.as_deref().map(bounded),
        "status": status,
        "nativeTask": {
            "nativeTaskId": call,
            "nativeToolCallId": call,
            "childNativeThreadIds": [],
            "status": status,
        },
    });
    if let (Some(summary), EventKind::TaskCompleted) = (summary, &kind) {
        payload["summary"] = Value::String(summary);
    }
    // A `swarm add` reply names the worker's conversation and model.
    let data = &event.payload["data"];
    let output_text = |key: &str| {
        data.pointer(&format!("/rawOutput/{key}"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    };
    if let Some(child) = output_text("conversation_id") {
        payload["childSessionId"] = Value::String(child.to_owned());
    }
    let model = output_text("model").or_else(|| {
        data.pointer("/rawInput/model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    });
    if let Some(model) = model {
        payload["model"] = Value::String(model.to_owned());
    }
    let mut task = ProviderEvent::new(
        event.provider.clone(),
        event.provider_instance_id.clone(),
        event.thread_id.clone(),
        kind,
        payload,
        None,
    );
    task.turn_id = event.turn_id.clone();
    Some(task)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_provider_protocol::ProviderKind;

    fn item(kind: EventKind, payload: Value) -> ProviderEvent {
        let mut event = ProviderEvent::new(
            ProviderKind::Other("antigravity".into()),
            "agy",
            "thread",
            kind,
            payload,
            None,
        );
        event.item_id = Some("call-1".into());
        event
    }

    #[test]
    fn invoke_subagent_calls_are_sub_agents_with_their_role_and_answer() {
        let started = item(
            EventKind::ItemStarted,
            json!({"title":"Run invoke_subagent","status":"inProgress","data":{
                "kind":"other","rawInput":{"Role":"Researcher","Prompt":"Find the bug"}}}),
        );
        let task = subagent_task(&started).unwrap();
        assert_eq!(task.kind, EventKind::TaskStarted);
        assert_eq!(task.payload["description"], "Researcher");
        assert_eq!(task.payload["prompt"], "Find the bug");
        assert_eq!(task.payload["nativeTask"]["nativeToolCallId"], "call-1");
        task.validate().unwrap();
        let done = item(
            EventKind::ItemCompleted,
            json!({"title":"Run invoke_subagent","status":"completed","data":{
                "kind":"other","rawInput":{"Role":"Researcher","Prompt":"Find the bug"},
                "rawOutput":"It was a typo."}}),
        );
        let task = subagent_task(&done).unwrap();
        assert_eq!(task.kind, EventKind::TaskCompleted);
        assert_eq!(task.payload["status"], "completed");
        assert_eq!(task.payload["summary"], "It was a typo.");
    }

    #[test]
    fn swarm_add_names_its_workers_and_other_calls_are_not_sub_agents() {
        let swarm = item(
            EventKind::ItemStarted,
            json!({"title":"Run swarm","data":{"rawInput":{
                "action":"add","name":"fixer","brief":"Fix tests","tasks":["a","b"]}}}),
        );
        let task = subagent_task(&swarm).unwrap();
        assert_eq!(task.payload["description"], "@fixer-1, @fixer-2");
        assert_eq!(
            task.payload["prompt"],
            "@fixer-1\nFix tests\n\na\n\n@fixer-2\nFix tests\n\nb"
        );
        let read_board = item(
            EventKind::ItemStarted,
            json!({"title":"Run swarm","data":{"rawInput":{"action":"list"}}}),
        );
        assert!(subagent_task(&read_board).is_none());
        let command = item(
            EventKind::ItemStarted,
            json!({"title":"Run invoke_subagent","data":{"kind":"execute"}}),
        );
        assert!(subagent_task(&command).is_none());
        let mcp = item(
            EventKind::ItemStarted,
            json!({"title":"Run invoke_subagent","data":{"_meta":{"is_mcp_tool_call":true}}}),
        );
        assert!(subagent_task(&mcp).is_none());
    }
}
