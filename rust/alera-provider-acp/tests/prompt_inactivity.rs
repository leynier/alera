//! A prompt the agent leaves silent fails its turn, retryable, and asks the
//! host for a new process; output restarts the window and running tools or
//! open requests pause it (T3 Code `3f905cac2e`, `990f31cac2`).

use alera_agent_transport::{JsonTransport, TransportError};
use alera_provider_acp::{AcpProvider, AcpProviderConfig};
use alera_provider_protocol::{EventKind, Provider, SessionStartInput, TurnInput};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;

const SESSION: &str = "native-session";
const WINDOW: Duration = Duration::from_secs(15 * 60);

/// Frames the test sends while the prompt runs; silence once none are left.
struct ChannelTransport {
    frames: mpsc::UnboundedReceiver<Value>,
}

#[async_trait]
impl JsonTransport for ChannelTransport {
    async fn send(&mut self, _message: Value) -> Result<(), TransportError> {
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

fn update(update: Value) -> Value {
    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":SESSION,"update":update}})
}

async fn running_prompt(
    timeout: Option<Duration>,
) -> (AcpProvider<ChannelTransport>, mpsc::UnboundedSender<Value>) {
    let (sender, frames) = mpsc::unbounded_channel();
    sender
        .send(json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}))
        .unwrap();
    sender
        .send(json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":SESSION}}))
        .unwrap();
    let mut provider = AcpProvider::with_transport(
        ChannelTransport { frames },
        AcpProviderConfig {
            prompt_inactivity_timeout: timeout,
            ..AcpProviderConfig::default()
        },
    );
    provider
        .start_session(SessionStartInput::new("app"))
        .await
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStarted
    );
    provider
        .send_turn(TurnInput::text("app", "Hello"))
        .await
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::TurnStarted
    );
    (provider, sender)
}

#[tokio::test(start_paused = true)]
async fn a_silent_prompt_fails_retryable_and_asks_for_a_new_process() {
    let (mut provider, _sender) = running_prompt(Some(WINDOW)).await;
    let started = Instant::now();
    let event = provider.next_event().await.unwrap().unwrap();
    assert_eq!(started.elapsed(), WINDOW);
    assert_eq!(event.kind, EventKind::TurnCompleted);
    assert!(event.turn_id.is_some());
    assert_eq!(event.payload["state"], "failed");
    assert_eq!(event.payload["error"]["data"]["retryable"], true);
    assert!(event.restarts_provider());
    assert_eq!(
        event.payload["errorMessage"],
        "The agent sent nothing for 15 minutes, so Alera stopped the turn and restarted the agent. Send a message to continue."
    );
    assert!(provider.session().unwrap().active_turn_id.is_none());
}

/// Sends `frame` after `delay`, while the provider waits for it.
fn send_later(sender: &mpsc::UnboundedSender<Value>, delay: Duration, frame: Value) {
    let sender = sender.clone();
    tokio::spawn(async move {
        tokio::time::sleep(delay).await;
        let _ = sender.send(frame);
    });
}

#[tokio::test(start_paused = true)]
async fn output_restarts_the_window_and_metadata_does_not() {
    let (mut provider, sender) = running_prompt(Some(WINDOW)).await;
    let started = Instant::now();
    let ten = Duration::from_secs(10 * 60);
    send_later(
        &sender,
        ten,
        update(
            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Hi"}}),
        ),
    );
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ContentDelta
    );
    send_later(
        &sender,
        ten,
        update(json!({"sessionUpdate":"usage_update","used":10,"size":100})),
    );
    provider.next_event().await.unwrap().unwrap();
    assert_eq!(started.elapsed(), ten + ten);
    let event = provider.next_event().await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::TurnCompleted);
    assert_eq!(started.elapsed(), ten + WINDOW);
}

#[tokio::test(start_paused = true)]
async fn a_long_gap_between_checks_is_host_sleep() {
    let (mut provider, _sender) = running_prompt(Some(WINDOW)).await;
    let first = tokio::time::timeout(Duration::from_secs(5 * 60), provider.next_event()).await;
    assert!(first.is_err());
    // Nothing checked the window for an hour: the host slept.
    tokio::time::sleep(Duration::from_secs(3600)).await;
    let woke = Instant::now();
    let event = provider.next_event().await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::TurnCompleted);
    assert_eq!(woke.elapsed(), WINDOW);
}

#[tokio::test(start_paused = true)]
async fn a_running_tool_pauses_the_window() {
    let (mut provider, sender) = running_prompt(Some(WINDOW)).await;
    sender
        .send(update(json!({"sessionUpdate":"tool_call","toolCallId":"t","kind":"execute","title":"make","status":"in_progress"})))
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ItemStarted
    );
    let paused = tokio::time::timeout(Duration::from_secs(3 * 3600), provider.next_event()).await;
    assert!(paused.is_err(), "a running tool is not silence");
    sender
        .send(update(
            json!({"sessionUpdate":"tool_call_update","toolCallId":"t","status":"completed"}),
        ))
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ItemCompleted
    );
    let started = Instant::now();
    let event = provider.next_event().await.unwrap().unwrap();
    assert!(event.restarts_provider());
    assert_eq!(started.elapsed(), WINDOW);
}

#[tokio::test(start_paused = true)]
async fn without_a_window_a_prompt_waits() {
    let (mut provider, _sender) = running_prompt(None).await;
    let waited = tokio::time::timeout(Duration::from_secs(24 * 3600), provider.next_event()).await;
    assert!(waited.is_err());
}
