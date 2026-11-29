use alera_agent_transport::MockTransport;
use alera_provider_pi::{PiProvider, PiProviderConfig};
use alera_provider_protocol::{
    EventKind, Provider, ProviderEvent, RequestId, RuntimeResponse, SessionStartInput,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const TITLE: &str = "[DB] Which database?";
const LINES: [&str; 2] = ["1. Postgres — Relational", "2. Mongo — Documents"];

fn tool_start() -> Value {
    json!({
        "type": "tool_execution_start",
        "toolCallId": "call-ask",
        "toolName": "ask_user_question",
        "args": { "questions": [{
            "question": "Which database?",
            "header": "DB",
            "options": [
                { "label": "Postgres", "description": "Relational" },
                { "label": "Mongo", "description": "Documents" }
            ]
        }] }
    })
}

fn select() -> Value {
    json!({
        "type": "extension_ui_request",
        "id": "ask",
        "method": "select",
        "title": TITLE,
        "options": [LINES[0], LINES[1], "Type something."]
    })
}

async fn started(after_start: Vec<Value>) -> PiProvider<MockTransport> {
    let mut script = vec![json!({
        "type": "response", "id": "alera-pi-1", "command": "get_state", "success": true,
        "data": { "sessionFile": "/tmp/pi/session.jsonl", "isStreaming": false }
    })];
    script.extend(after_start);
    let mut provider = PiProvider::new(MockTransport::new(script), PiProviderConfig::default());
    provider
        .start_session(SessionStartInput::new("thread"))
        .await
        .unwrap();
    for kind in [EventKind::SessionStarted, EventKind::ThreadStarted] {
        assert_eq!(next(&mut provider).await.kind, kind);
    }
    provider
}

async fn next(provider: &mut PiProvider<MockTransport>) -> ProviderEvent {
    let event = provider.next_event().await.unwrap().unwrap();
    event.validate().unwrap();
    event
}

async fn answer(provider: &mut PiProvider<MockTransport>, id: &str, value: &str) {
    let mut answers = BTreeMap::new();
    answers.insert(id.to_owned(), json!(value));
    provider
        .respond(RuntimeResponse::UserInput {
            request_id: RequestId::String(id.into()),
            answers,
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn an_ask_user_question_select_is_a_structured_question() {
    let mut provider = started(vec![tool_start(), select()]).await;
    assert_eq!(next(&mut provider).await.kind, EventKind::ItemStarted);
    let request = next(&mut provider).await;
    let question = &request.runtime_request.unwrap().questions[0];
    assert_eq!(question.header, "DB");
    assert_eq!(question.question, "Which database?");
    assert_eq!(question.allow_custom_answer, Some(true));
    let options: Vec<(&str, &str, Option<&str>)> = question
        .options
        .iter()
        .map(|option| {
            (
                option.label.as_str(),
                option.description.as_str(),
                option.value.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        options,
        vec![
            ("Postgres", "Relational", Some(LINES[0])),
            ("Mongo", "Documents", Some(LINES[1])),
        ]
    );
    answer(&mut provider, "ask", LINES[1]).await;
    assert_eq!(
        provider.transport().writes().last().unwrap()["value"],
        LINES[1]
    );
}

#[tokio::test]
async fn a_custom_answer_picks_the_trailing_line_and_answers_the_follow_up_input() {
    let follow_up = json!({
        "type": "extension_ui_request",
        "id": "typed",
        "method": "input",
        "title": format!("{TITLE}\n\n{}\n{}\n\nType your answer", LINES[0], LINES[1]),
        "placeholder": ""
    });
    let after = json!({ "type": "extension_ui_request", "method": "notify", "message": "done" });
    let mut provider = started(vec![tool_start(), select(), follow_up, after]).await;
    next(&mut provider).await;
    next(&mut provider).await;
    answer(&mut provider, "ask", "SQLite").await;
    assert_eq!(
        provider.transport().writes().last().unwrap()["value"],
        "Type something."
    );
    assert_eq!(next(&mut provider).await.kind, EventKind::RequestResolved);
    // The follow-up is answered without a request of its own.
    assert_eq!(next(&mut provider).await.kind, EventKind::RuntimeWarning);
    let wire = provider.transport().writes().last().unwrap();
    assert_eq!(wire["type"], "extension_ui_response");
    assert_eq!(wire["id"], "typed");
    assert_eq!(wire["value"], "SQLite");
}

#[tokio::test]
async fn a_select_no_tool_call_asked_stays_a_plain_select() {
    let mut provider = started(vec![select()]).await;
    let request = next(&mut provider).await;
    let question = &request.runtime_request.unwrap().questions[0];
    assert_eq!(question.options.len(), 3);
    assert_eq!(question.allow_custom_answer, Some(false));
}

#[tokio::test]
async fn titles_show_once_and_blank_ones_read_question() {
    let titled = json!({
        "type": "extension_ui_request", "id": "pick", "method": "select",
        "title": "Pick a branch", "options": ["main", "dev"]
    });
    let blank = json!({
        "type": "extension_ui_request", "id": "blank", "method": "input", "title": " "
    });
    let mut provider = started(vec![titled, blank]).await;
    let question = next(&mut provider).await.runtime_request.unwrap().questions[0].clone();
    assert_eq!(question.header, "Question");
    assert_eq!(question.question, "Pick a branch");
    let question = next(&mut provider).await.runtime_request.unwrap().questions[0].clone();
    assert_eq!(question.header, "Question");
    assert_eq!(question.question, "Question");
}
