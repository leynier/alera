//! A wrapper that polls work the agent reports only on disk asks for a tick
//! while the agent is silent, and detached children it follows pause the
//! silent-prompt window.

use alera_agent_transport::{JsonTransport, TransportError};
use alera_provider_acp::{AcpProvider, AcpProviderConfig, ACP_TICK_EVENT};
use alera_provider_protocol::{EventKind, Provider, SessionStartInput, TurnInput};
use async_trait::async_trait;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::mpsc;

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

async fn started(
    timeout: Option<Duration>,
) -> (AcpProvider<ChannelTransport>, mpsc::UnboundedSender<Value>) {
    let (sender, frames) = mpsc::unbounded_channel();
    sender
        .send(json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentCapabilities":{},"authMethods":[]}}))
        .unwrap();
    sender
        .send(json!({"jsonrpc":"2.0","id":2,"result":{"sessionId":"native"}}))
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
    (provider, sender)
}

#[tokio::test(start_paused = true)]
async fn a_silent_agent_yields_a_tick_only_when_asked() {
    let (mut provider, _sender) = started(None).await;
    provider.set_event_tick(Some(Duration::from_secs(1)));
    let tick = provider.next_event().await.unwrap().unwrap();
    assert_eq!(tick.kind, EventKind::Unknown(ACP_TICK_EVENT.into()));
    provider.set_event_tick(None);
    let waited = tokio::time::timeout(Duration::from_secs(3600), provider.next_event()).await;
    assert!(waited.is_err(), "no tick once none is asked for");
}

#[tokio::test(start_paused = true)]
async fn a_running_prompt_ticks_and_detached_children_pause_its_window() {
    let window = Duration::from_secs(60);
    let (mut provider, _sender) = started(Some(window)).await;
    provider
        .send_turn(TurnInput::text("app", "Hello"))
        .await
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::TurnStarted
    );
    provider.set_event_tick(Some(Duration::from_secs(5)));
    provider.set_detached_children_working(true);
    // Well past the window, the prompt still waits on its children.
    for _ in 0..30 {
        let event = provider.next_event().await.unwrap().unwrap();
        assert_eq!(event.kind, EventKind::Unknown(ACP_TICK_EVENT.into()));
    }
    provider.set_detached_children_working(false);
    provider.set_event_tick(None);
    let event = provider.next_event().await.unwrap().unwrap();
    assert_eq!(event.kind, EventKind::TurnCompleted);
}
