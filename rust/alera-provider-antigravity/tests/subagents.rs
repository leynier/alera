//! agy 1.5 sub-agents through the provider, after T3 Code's
//! `AntigravityAdapterV2.test.ts`: an `invoke_subagent` call's child is read
//! from the profile into items under the call, stays running past the call
//! and its turn, and ends once its records show it idle, polled while the
//! agent says nothing.

use alera_agent_transport::{JsonTransport, TransportError};
use alera_provider_antigravity::{AntigravityProvider, AntigravityProviderConfig};
use alera_provider_protocol::{EventKind, Provider, ProviderEvent, SessionStartInput, TurnInput};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

const ROOT: &str = "7d40e54d-5977-4239-940b-246cdd81a12b";
const CHILD: &str = "a357bf2720914589dd1ec49f7a816115";
const CALL: &str = "call_11340266277043349041";
const PROMPT: &str = "Read README.md and report the marker";

/// Frames the test sends; silence once none are left.
struct ChannelTransport {
    frames: mpsc::UnboundedReceiver<Value>,
    writes: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl JsonTransport for ChannelTransport {
    async fn send(&mut self, message: Value) -> Result<(), TransportError> {
        self.writes.lock().unwrap().push(message);
        Ok(())
    }

    async fn recv(&mut self) -> Result<Option<Value>, TransportError> {
        match self.frames.recv().await {
            Some(frame) => Ok(Some(frame)),
            None => std::future::pending().await,
        }
    }

    async fn close(&mut self) -> Result<(), TransportError> {
        Ok(())
    }
}

fn write_json(profile: &Path, segments: &[&str], value: Value) {
    let mut path = profile.join("antigravity-acp").join("brain");
    for segment in segments {
        path.push(segment);
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, value.to_string()).unwrap();
}

fn child_records(profile: &Path) {
    write_json(
        profile,
        &[
            ROOT,
            ".system_generated",
            "subagents",
            &format!("{CHILD}.json"),
        ],
        json!({"conversationId": CHILD, "state": "SUBAGENT_STATE_ALIVE",
            "subagentDescriptor": {"typeName": "research", "role": "Readme Reader"}}),
    );
    write_json(
        profile,
        &[CHILD, ".system_generated", "messages", "launch.json"],
        json!({"sender": ROOT, "content": PROMPT, "sourceMetadata": {"tool": {
            "conversationId": ROOT,
            "toolCall": {"id": CALL, "name": "invoke_subagent",
                "argumentsJson": json!({"Role": "Readme Reader", "Prompt": PROMPT}).to_string()}}}}),
    );
    let logs = profile
        .join("antigravity-acp/brain")
        .join(CHILD)
        .join(".system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    let lines = [
        json!({"step_index":0,"type":"SYSTEM_MESSAGE","status":"DONE","content": format!("[Message] sender={ROOT} content={PROMPT}")}),
        json!({"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","content":"marker 4242 found"}),
    ];
    let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(logs.join("transcript.jsonl"), body).unwrap();
}

fn update(update: Value) -> Value {
    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":ROOT,"update":update}})
}

async fn next(provider: &mut AntigravityProvider<ChannelTransport>) -> ProviderEvent {
    tokio::time::timeout(Duration::from_secs(10), provider.next_event())
        .await
        .expect("an event in time")
        .unwrap()
        .unwrap()
}

#[tokio::test]
async fn a_detached_child_shows_under_its_call_and_ends_once_idle() {
    let profile = tempfile::tempdir().unwrap();
    child_records(profile.path());
    let (sender, frames) = mpsc::unbounded_channel();
    let writes = Arc::new(Mutex::new(Vec::new()));
    for frame in [
        json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},
            "authMethods":[{"id":"oauth-personal","name":"Personal OAuth"}]}}),
        json!({"jsonrpc":"2.0","id":2,"result":{}}),
        json!({"jsonrpc":"2.0","id":3,"result":{"sessionId":ROOT}}),
    ] {
        sender.send(frame).unwrap();
    }
    let transport = ChannelTransport {
        frames,
        writes: writes.clone(),
    };
    let config = AntigravityProviderConfig {
        profile_dir: Some(profile.path().to_owned()),
        request_timeout: Duration::from_secs(2),
        ..Default::default()
    };
    let mut provider = AntigravityProvider::with_transport(transport, config).unwrap();
    assert!(!provider.subagent_capabilities().native_child_sessions);
    provider
        .start_session(SessionStartInput::new("app-thread"))
        .await
        .unwrap();
    assert!(provider.subagent_capabilities().native_child_sessions);
    assert!(!provider.subagent_capabilities().stop);
    provider
        .send_turn(TurnInput::text("app-thread", "Delegate"))
        .await
        .unwrap();
    let prompt_id = writes
        .lock()
        .unwrap()
        .iter()
        .rev()
        .find(|write| write["method"] == "session/prompt")
        .map(|write| write["id"].clone())
        .unwrap();
    let call = json!({"Role": "Readme Reader", "Prompt": PROMPT});
    for frame in [
        update(
            json!({"sessionUpdate":"tool_call","toolCallId":CALL,"title":"Run invoke_subagent",
            "kind":"other","status":"in_progress","rawInput":call}),
        ),
        update(
            json!({"sessionUpdate":"tool_call_update","toolCallId":CALL,"status":"completed",
            "rawOutput":"Subagent started"}),
        ),
        update(json!({"sessionUpdate":"usage_update","used":10,"size":100})),
        json!({"jsonrpc":"2.0","id":prompt_id,"result":{"stopReason":"end_turn"}}),
    ] {
        sender.send(frame).unwrap();
    }
    let mut seen = Vec::new();
    loop {
        let event = next(&mut provider).await;
        let done = event.kind == EventKind::TurnCompleted;
        seen.push(event);
        if done {
            break;
        }
    }
    assert!(seen
        .iter()
        .any(|e| e.kind == EventKind::TaskStarted && e.payload["taskId"] == CALL));
    assert!(
        !seen.iter().any(|e| e.kind == EventKind::TaskCompleted),
        "the call's end leaves its child running"
    );
    let reply = seen
        .iter()
        .find(|e| e.item_id.as_deref() == Some(&format!("{CHILD}:step:1:assistant")))
        .expect("the child's reply shows");
    assert_eq!(reply.payload["parentToolUseId"], CALL);
    assert_eq!(reply.payload["data"]["text"], "marker 4242 found");
    let held = next(&mut provider).await;
    assert_eq!(held.kind, EventKind::TaskStarted);
    assert!(held.task_awaited());
    // The child goes idle while the agent stays silent.
    write_json(
        profile.path(),
        &[ROOT, ".system_generated", "messages", "idle.json"],
        json!({"id":"idle","sender":"system","priority":"MESSAGE_PRIORITY_HIGH",
            "content": format!("Subagent {CHILD} has gone idle."),
            "sourceMetadata": {"conversationId": CHILD}}),
    );
    let done = next(&mut provider).await;
    assert_eq!(done.kind, EventKind::TaskCompleted);
    assert_eq!(done.payload["taskId"], CALL);
    assert_eq!(done.payload["status"], "completed");
    assert_eq!(done.payload["summary"], "marker 4242 found");
    drop(sender);
}
