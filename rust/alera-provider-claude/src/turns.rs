use super::*;
use crate::skills::{
    claude_user_message_content, claude_user_message_content_from, discover, user_invocable_skills,
    SkillEnvironment,
};
use alera_provider_protocol::skill_mentions;
use claude_agent_sdk::UserPrompt;

impl ClaudeProvider {
    pub(super) async fn send_native_turn(
        &mut self,
        input: TurnInput,
    ) -> Result<TurnStartResult, ProviderError> {
        input.validate()?;
        if input.options.keys().any(|key| {
            !matches!(
                key.as_str(),
                "appUserItemId" | "reasoningEffort" | "skillMentionsFrom"
            )
        }) {
            return Err(ProviderError::Unsupported(
                "Claude Code turn options are not supported by this adapter".into(),
            ));
        }
        let app_user_item_id = input
            .options
            .get("appUserItemId")
            .map(|value| {
                value
                    .as_str()
                    .filter(|id| !id.trim().is_empty())
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        ProviderError::Validation("appUserItemId must be a nonempty string".into())
                    })
            })
            .transpose()?;
        // The host quotes earlier messages ahead of the new one after a
        // handoff; their skill mentions are history, not this turn's skill.
        let mentions_from = match input.options.get("skillMentionsFrom") {
            None => 0,
            Some(value) => value
                .as_u64()
                .and_then(|from| usize::try_from(from).ok())
                .filter(|from| input.input.is_char_boundary(*from))
                .ok_or_else(|| {
                    ProviderError::Validation(
                        "skillMentionsFrom must be a character offset of the input".into(),
                    )
                })?,
        };
        let effort = alera_provider_protocol::reasoning_effort(&input.options)?.map(str::to_owned);
        if let Some(effort) = &effort {
            reasoning_effort::validate(effort)?;
        }
        let session = self
            .session
            .clone()
            .ok_or_else(|| ProviderError::InvalidState("session has not started".into()))?;
        if input.thread_id != session.thread_id {
            return Err(ProviderError::Validation(
                "turn threadId does not match session".into(),
            ));
        }
        if session.active_turn_id.is_some()
            || matches!(
                session.status,
                SessionStatus::Running | SessionStatus::Waiting
            )
        {
            return Err(ProviderError::Rejected {
                class: alera_provider_protocol::FailureClass::PreviousTurnActive,
                detail:
                    "cannot start a Claude turn while another turn is active or awaiting an event"
                        .into(),
            });
        }
        if self.closed {
            return Err(ProviderError::Closed);
        }
        if let Some(model) = &input.model {
            if session.model.as_deref() != Some(model.as_str()) {
                return Err(ProviderError::Unsupported(
                    "Claude model switching is not enabled by this adapter".into(),
                ));
            }
        }
        if self.client.is_none() {
            return Err(ProviderError::InvalidState(
                "session client is unavailable".into(),
            ));
        }
        let environment = SkillEnvironment::new(&self.config.options, session.cwd.as_deref());
        let budget = self.attachment_budget;
        let (text, attached) = (input.input.clone(), input.attachments.clone());
        let prepared = tokio::task::spawn_blocking(move || {
            attachments::prepare_prompt(&text, &attached, budget)
        })
        .await
        .map_err(|error| {
            ProviderError::Protocol(format!("Claude attachment preparation failed: {error}"))
        })??;
        let content =
            user_message_content(&prepared.text, prepared.media, environment, mentions_from).await;
        // Claude echoes the blocks it received, so correlation uses their text.
        let submitted_prompt =
            user_messages::prompt_text(&content).unwrap_or_else(|| prepared.text.clone());
        self.apply_turn_effort(effort).await?;
        self.apply_interaction_mode(input.interaction_mode).await?;
        let next_turn = self.next_turn + 1;
        let turn_id = format!("turn:claude:{next_turn}");
        let previous_streamed_text_message_ids = self.streamed_text_message_ids.clone();
        let previous_streamed_thinking_message_ids = self.streamed_thinking_message_ids.clone();
        let previous_streamed_text_unscoped = self.streamed_text_unscoped;
        let previous_streamed_thinking_unscoped = self.streamed_thinking_unscoped;
        let previous_stream_message_id = self.stream_message_id.clone();
        let previous_open_items = std::mem::take(&mut self.open_items);
        let previous_stream_items = std::mem::take(&mut self.stream_items);
        let previous_status = session.status;
        let previous_active_turn_id = session.active_turn_id.clone();
        self.streamed_text_message_ids.clear();
        self.streamed_thinking_message_ids.clear();
        self.streamed_text_unscoped = false;
        self.streamed_thinking_unscoped = false;
        self.stream_message_id = None;
        self.open_items = HashMap::new();
        self.stream_items = HashMap::new();
        *self.active_turn_id.lock().await = Some(turn_id.clone());
        if let Some(session) = &mut self.session {
            session.status = SessionStatus::Running;
            session.active_turn_id = Some(turn_id.clone());
        }
        let send_result = self
            .client
            .as_ref()
            .expect("client checked before turn state setup")
            .send_user_message(UserPrompt::content(content))
            .await;
        if let Err(error) = send_result {
            *self.active_turn_id.lock().await = previous_active_turn_id.clone();
            self.streamed_text_message_ids = previous_streamed_text_message_ids;
            self.streamed_thinking_message_ids = previous_streamed_thinking_message_ids;
            self.streamed_text_unscoped = previous_streamed_text_unscoped;
            self.streamed_thinking_unscoped = previous_streamed_thinking_unscoped;
            self.stream_message_id = previous_stream_message_id;
            self.open_items = previous_open_items;
            self.stream_items = previous_stream_items;
            if let Some(session) = &mut self.session {
                session.status = previous_status;
                session.active_turn_id = previous_active_turn_id;
            }
            self.pending.lock().await.clear();
            return Err(sdk_error(error));
        }
        self.next_turn = next_turn;
        self.attachment_budget.commit(prepared.used);
        self.turn_failure = Default::default();
        self.turn_signals = Default::default();
        self.turn_signals.compact_command =
            input.attachments.is_empty() && input.input.trim().eq_ignore_ascii_case("/compact");
        self.pending_user_prompt = Some(user_messages::UserPromptCorrelation {
            turn_id: turn_id.clone(),
            app_user_item_id,
            text: submitted_prompt,
        });
        let mut payload = json!({});
        if let Some(model) = session.model {
            payload["model"] = Value::String(model);
        }
        self.queue(self.event(
            EventKind::TurnStarted,
            payload.clone(),
            self.raw("turn", payload),
        ));
        self.queue_permission_notice();
        Ok(TurnStartResult {
            thread_id: input.thread_id,
            turn_id,
            native_turn_id: None,
        })
    }

    /// Claude's plan mode is a session permission mode, so a turn that changes
    /// Alera's interaction mode switches it before the prompt is sent.
    /// A turn's effort goes to the running session through
    /// `apply_flag_settings`, as T3 Code applies a live selection, so changing
    /// it needs no restart. The host sends the chat's effort with every turn,
    /// so a turn without one returns the session to the model's default
    /// (`effortLevel: null`).
    async fn apply_turn_effort(&mut self, effort: Option<String>) -> Result<(), ProviderError> {
        if effort == self.session_effort {
            return Ok(());
        }
        self.client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?
            .apply_flag_settings(serde_json::json!({ "effortLevel": effort }))
            .await
            .map_err(sdk_error)?;
        self.session_effort = effort;
        Ok(())
    }

    async fn apply_interaction_mode(&mut self, mode: InteractionMode) -> Result<(), ProviderError> {
        let plan = mode == InteractionMode::Plan;
        if plan == self.plan_interaction.load(Ordering::SeqCst) {
            return Ok(());
        }
        if plan {
            self.client
                .as_ref()
                .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?
                .set_permission_mode("plan")
                .await
                .map_err(sdk_error)?;
        } else {
            self.restore_launch_permission_mode().await?;
        }
        self.plan_interaction.store(plan, Ordering::SeqCst);
        Ok(())
    }
}

/// The prompt with a `$name` mention dispatched as Claude's `/name` command.
/// Skills are discovered again for every send, as T3 Code does, so a skill
/// added or switched off mid-session takes effect.
async fn user_message_content(
    text: &str,
    media: Option<Vec<Value>>,
    environment: SkillEnvironment,
    mentions_from: usize,
) -> Value {
    if skill_mentions(&text[mentions_from..]).is_empty() {
        return match media {
            None => Value::String(text.to_string()),
            Some(media) => claude_user_message_content(text, Some(media), &HashMap::new()),
        };
    }
    let skills = tokio::task::spawn_blocking(move || discover(&environment))
        .await
        .unwrap_or_default();
    claude_user_message_content_from(text, media, &user_invocable_skills(skills), mentions_from)
}
