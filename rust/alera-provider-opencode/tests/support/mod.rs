//! An OpenCode transport whose event stream the test feeds, and a started
//! session with one turn.
#![allow(dead_code)]

use alera_provider_opencode::opencode_agent_sdk::HttpError;
use alera_provider_opencode::{
    ByteStream, HttpRequest, HttpResponse, HttpTransport, MockHttpTransport, OpenCodeGeneration,
    OpenCodeProvider, OpenCodeProviderConfig,
};
use alera_provider_protocol::{EventKind, Provider, SessionStartInput, TurnInput};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct EventTransport {
    pub http: MockHttpTransport,
    events: Arc<Mutex<VecDeque<Vec<u8>>>>,
    held_open: Arc<AtomicBool>,
}

impl EventTransport {
    /// Keeps the stream open once its events run out, as a server's does.
    pub fn hold_open(&self) {
        self.held_open.store(true, Ordering::SeqCst);
    }

    pub fn push(&self, event: &Value) {
        self.events
            .lock()
            .unwrap()
            .push_back(format!("data: {event}\n\n").into_bytes());
    }
}

#[async_trait]
impl HttpTransport for EventTransport {
    async fn request(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        self.http.request(request).await
    }

    async fn open_stream(&self, _request: HttpRequest) -> Result<Box<dyn ByteStream>, HttpError> {
        Ok(Box::new(self.clone()))
    }
}

#[async_trait]
impl ByteStream for EventTransport {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, HttpError> {
        let next = self.events.lock().unwrap().pop_front();
        if next.is_none() && self.held_open.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        Ok(next)
    }

    async fn close(&mut self) -> Result<(), HttpError> {
        self.events.lock().unwrap().clear();
        Ok(())
    }
}

pub async fn started(
    generation: OpenCodeGeneration,
) -> (OpenCodeProvider<EventTransport>, EventTransport, String) {
    started_with_resume(generation, false).await
}

pub async fn started_with_resume(
    generation: OpenCodeGeneration,
    resume: bool,
) -> (OpenCodeProvider<EventTransport>, EventTransport, String) {
    let transport = EventTransport::default();
    transport
        .http
        .push_response(HttpResponse::new(200, br#"{"id":"ses_native"}"#));
    if resume {
        // A resumed session gets the runtime mode's permission rules again.
        transport
            .http
            .push_response(HttpResponse::new(200, br#"{"id":"ses_native"}"#));
    }
    // The session start lists commands; a failed listing publishes nothing.
    transport
        .http
        .push_response(HttpResponse::new(404, Vec::new()));
    transport
        .http
        .push_response(HttpResponse::new(204, Vec::new()));
    let mut provider = OpenCodeProvider::new(
        transport.clone(),
        OpenCodeProviderConfig {
            generation,
            ..OpenCodeProviderConfig::default()
        },
    );
    provider.initialize().await.unwrap();
    let mut session_input = SessionStartInput::new("app-thread");
    if resume {
        session_input.resume_thread_id = Some("ses_native".into());
    }
    provider.start_session(session_input).await.unwrap();
    let turn = provider
        .send_turn(TurnInput::text("app-thread", "unique QA user prompt"))
        .await
        .unwrap();
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::ThreadStarted
    );
    assert_eq!(
        provider.next_event().await.unwrap().unwrap().kind,
        EventKind::TurnStarted
    );
    (provider, transport, turn.native_turn_id.unwrap())
}
