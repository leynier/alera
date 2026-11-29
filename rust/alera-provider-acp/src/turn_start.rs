//! `session/prompt`: starting an ACP turn.

use crate::config::AcpFlavor;
use crate::runtime_response::acp_error;
use crate::transport::raw;
use crate::AcpProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{
    EventKind, Provider, ProviderError, ProviderEvent, ProviderRefs, SessionStatus, TurnInput,
    TurnStartResult,
};
use serde_json::json;
use uuid::Uuid;

impl<T: JsonTransport> AcpProvider<T> {
    pub(crate) async fn start_prompt(
        &mut self,
        input: TurnInput,
    ) -> Result<TurnStartResult, ProviderError> {
        input.validate()?;
        self.ensure_open()?;
        let session = self
            .session
            .clone()
            .ok_or_else(|| ProviderError::InvalidState("start an ACP session first".into()))?;
        if session.thread_id != input.thread_id {
            return Err(ProviderError::InvalidState(
                "turn threadId does not match active ACP session".into(),
            ));
        }
        if session.active_turn_id.is_some() {
            return Err(ProviderError::InvalidState(
                "cannot start an ACP turn while another turn is active".into(),
            ));
        }
        if input.options.keys().any(|key| key != "reasoningEffort") {
            return Err(ProviderError::Unsupported(
                "ACP turn options require a provider flavor mapping".into(),
            ));
        }
        let prompt = crate::attachments::prompt_blocks(&input, self.prompt_capabilities()).await?;
        self.apply_interaction_mode(&session.native_thread_id, input.interaction_mode)
            .await?;
        self.apply_turn_model(&session.native_thread_id, input.model.as_deref())
            .await?;
        if let Some(effort) = alera_provider_protocol::reasoning_effort(&input.options)? {
            self.apply_reasoning_effort(&session.native_thread_id, effort)
                .await?;
        }
        let model = self
            .session
            .as_ref()
            .and_then(|active| active.model.clone());
        let turn_id = format!("turn:{}", Uuid::new_v4());
        let prompt_meta = (self.config.flavor == AcpFlavor::Grok)
            .then(|| json!({"promptId": turn_id, "requestId": turn_id}));
        let prompt_id = self
            .client
            .begin_prompt_with_meta(
                &session.native_thread_id,
                prompt.clone(),
                prompt_meta.clone(),
            )
            .await
            .map_err(acp_error)?;
        let mut prompt_params = json!({
            "sessionId": session.native_thread_id,
            "prompt": recorded_prompt(&prompt)
        });
        if let Some(meta) = prompt_meta {
            prompt_params["_meta"] = meta;
        }
        let mut started = ProviderEvent::new(
            self.kind(),
            self.config.provider_instance_id.clone(),
            input.thread_id.clone(),
            EventKind::TurnStarted,
            json!({ "model": model }),
            Some(raw(
                "session/prompt",
                json!({
                    "jsonrpc":"2.0",
                    "id":prompt_id.as_value(),
                    "method":"session/prompt",
                    "params":prompt_params
                }),
            )),
        );
        started.turn_id = Some(turn_id.clone());
        started.provider_refs = Some(ProviderRefs {
            provider_turn_id: None,
            provider_item_id: None,
            provider_request_id: Some(prompt_id.to_string()),
        });
        self.queue_event(started)?;
        self.prompt_id = Some(prompt_id);
        if self.config.prompt_inactivity_timeout.is_some() {
            self.prompt_watch.arm(crate::prompt_watch::Now::current());
        }
        self.children.reset_turn();
        self.plans.turn_started();
        self.prompt_lifecycle.prompt_sent();
        self.prompt_meta_id = (self.config.flavor == AcpFlavor::Grok).then(|| turn_id.clone());
        if let Some(active) = self.session.as_mut() {
            active.status = SessionStatus::Running;
            active.active_turn_id = Some(turn_id.clone());
        }
        Ok(TurnStartResult {
            thread_id: input.thread_id,
            turn_id,
            native_turn_id: None,
        })
    }
}

/// The prompt as the turn's raw event keeps it: native attachments without
/// their bytes or text.
fn recorded_prompt(prompt: &[serde_json::Value]) -> Vec<serde_json::Value> {
    prompt
        .iter()
        .map(
            |block| match block.get("type").and_then(serde_json::Value::as_str) {
                Some("image") => json!({"type": "image", "mimeType": block.get("mimeType")}),
                Some("resource") => {
                    json!({"type": "resource", "uri": block.pointer("/resource/uri")})
                }
                _ => block.clone(),
            },
        )
        .collect()
}
