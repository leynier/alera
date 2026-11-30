//! Runtime requests are persisted with app-owned ids. Native request ids are
//! kept in memory for the live provider and in the core native-id table.

use alera_provider_protocol::{
    ApprovalDecision, ElicitationAction, ProviderEvent, RequestId, RequestKind, RuntimeResponse,
};
use serde_json::{json, Value};

use crate::terminal_host::host_error::{HostError, HostResult};

use super::commands::{conflict, unsupported, CallerCtx};
use super::ids::{native_key, new_id, now};
use super::request_view::{build_request_view, is_approval};
use super::session::ChatSession;
use super::wire::ChatRequest;

impl ChatSession {
    pub(super) async fn open_request(&mut self, event: &ProviderEvent) {
        let Some(request) = event.runtime_request.as_ref() else {
            return;
        };
        let native = serde_json::to_value(&request.request_id).unwrap_or(Value::Null);
        let kind = self.epoch_kind("request");
        let key = native_key(&kind, &native);
        if let Some(request_id) = self.native_ids.get(&key).cloned() {
            if self
                .header
                .pending_requests
                .iter()
                .any(|pending| pending.request_id == request_id)
            {
                return;
            }
        }
        let request_id = new_id("request");
        self.native_ids.insert(key, request_id.clone());
        self.map_native("request", native.clone(), &request_id)
            .await;
        let item_id = request.item_id.as_deref().and_then(|native_item| {
            self.native_ids
                .get(&native_key(
                    &self.epoch_kind("item"),
                    &Value::String(native_item.to_owned()),
                ))
                .cloned()
        });
        let view = build_request_view(
            &self.header.provider,
            request_id.clone(),
            request,
            &event.payload,
            self.app_turn_id(event),
            item_id,
            &now(),
        );
        self.record_request_history(&view, "pending", None, None);
        self.open_requests.push(super::session::OpenRequest {
            request_id,
            native: request.request_id.clone(),
        });
        self.header.pending_requests.push(view);
        self.set_status("waiting");
        self.pending.session();
    }

    /// The provider settled a request itself (timeout, auto-approval, or a
    /// native response). The app request remains in the event stream until
    /// this method removes it from the pending snapshot.
    pub(super) fn resolve_request_from_provider(&mut self, event: &ProviderEvent) {
        let Some(native_text) = event.request_id.as_deref() else {
            return;
        };
        let app_id = if let Some(request) = self
            .header
            .pending_requests
            .iter()
            .find(|request| request.request_id == native_text)
        {
            request.request_id.clone()
        } else if let Some(open) = self.open_requests.iter().find(|open| {
            open.native.to_string() == native_text
                || open.native.to_string().trim_matches('"') == native_text
        }) {
            open.request_id.clone()
        } else {
            return;
        };
        if let Some(row) = self
            .header
            .pending_requests
            .iter()
            .find(|request| request.request_id == app_id)
            .cloned()
        {
            self.record_request_history(&row, "providerResolved", None, None);
        }
        self.header
            .pending_requests
            .retain(|request| request.request_id != app_id);
        self.open_requests.retain(|open| open.request_id != app_id);
        self.refresh_waiting_status();
    }

    pub(super) async fn respond(
        &mut self,
        runtime_request_id: &str,
        response: Value,
        ctx: &CallerCtx,
    ) -> HostResult<Value> {
        let Some(index) = self
            .header
            .pending_requests
            .iter()
            .position(|request| request.request_id == runtime_request_id)
        else {
            return Err(conflict(
                "request_resolved",
                "This request was already answered or has expired.",
            ));
        };
        let row = self.header.pending_requests[index].clone();
        if row.answer_by.as_deref() == Some(super::session_runtime_requests::ANSWER_BY_HOST) {
            // A secret card is answered only by a person in the app, through
            // `agentChat.secret.provide`; never by `respond` or a parent agent.
            return Err(unsupported(
                "Only a person can answer this request, from the app.",
            ));
        }
        if row.answer_by.as_deref() == Some(ANSWER_BY_MESSAGE) {
            return self.answer_by_message(row, response, ctx).await;
        }
        let Some(open) = self
            .open_requests
            .iter()
            .find(|open| open.request_id == runtime_request_id)
            .cloned()
        else {
            return Err(conflict(
                "request_resolved",
                "The provider is no longer waiting for this request.",
            ));
        };
        let native = native_response(&row, open.native, &response)?;
        let deadline = self.deps.stop_timing.control;
        let Some(provider) = self.provider.as_mut() else {
            return Err(conflict(
                "request_resolved",
                "The provider for this request is no longer running.",
            ));
        };
        super::session_stop::within(deadline, provider.respond(native)).await?;
        self.events_armed = true;
        self.record_request_history(&row, "resolved", Some(&response), Some(&ctx.actor));
        self.record_answer_text(&row, &response);
        self.header.pending_requests.remove(index);
        self.open_requests
            .retain(|request| request.request_id != runtime_request_id);
        self.refresh_waiting_status();
        Ok(json!({"resolved": true}))
    }

    /// Declines every pending approval before a redirecting message is
    /// admitted. [request_ids] are the approvals the sender saw: one that
    /// arrived since, or one already answered, refuses the whole send before
    /// anything is declined, so the message never overrides an approval its
    /// sender did not see.
    pub(super) async fn decline_for_redirect(
        &mut self,
        request_ids: &[String],
        ctx: &CallerCtx,
    ) -> HostResult<()> {
        let mut responses = Vec::with_capacity(request_ids.len());
        for request_id in request_ids {
            let row = self
                .header
                .pending_requests
                .iter()
                .find(|request| &request.request_id == request_id)
                .filter(|request| is_approval(kind_of(request)))
                .ok_or_else(|| {
                    conflict(
                        APPROVALS_CHANGED,
                        "An approval was already answered, so your message wasn't sent.",
                    )
                })?;
            let decision = ["decline", "cancel"]
                .into_iter()
                .find(|decision| row.decisions.iter().any(|offered| offered == decision))
                .ok_or_else(|| unsupported("This approval cannot be declined."))?;
            if !self
                .open_requests
                .iter()
                .any(|open| &open.request_id == request_id)
            {
                return Err(conflict(
                    "request_resolved",
                    "The provider is no longer waiting for this request.",
                ));
            }
            responses.push((
                request_id.clone(),
                json!({"type": "approval", "decision": decision}),
            ));
        }
        if self.header.pending_requests.iter().any(|request| {
            is_approval(kind_of(request)) && !request_ids.contains(&request.request_id)
        }) {
            return Err(conflict(
                APPROVALS_CHANGED,
                "Another approval arrived, so your message wasn't sent.",
            ));
        }
        // A provider failure part way leaves the earlier declines in place;
        // the send then fails and the message stays with its sender.
        for (request_id, response) in responses {
            self.respond(&request_id, response, ctx).await?;
        }
        Ok(())
    }

    /// Expires the provider's open requests of `turn_id`, or all of them.
    /// A question answered by message outlives its provider and its turn.
    pub(super) fn expire_requests_of_turn(&mut self, turn_id: Option<&str>) {
        let expires = |request: &ChatRequest| {
            request.answer_by.as_deref() != Some(ANSWER_BY_MESSAGE)
                && turn_id.is_none_or(|id| request.turn_id.as_deref() == Some(id))
        };
        let expired: Vec<_> = self
            .header
            .pending_requests
            .iter()
            .filter(|request| expires(request))
            .cloned()
            .collect();
        for request in expired {
            self.record_request_history(&request, "expired", None, None);
        }
        self.header
            .pending_requests
            .retain(|request| !expires(request));
        self.open_requests.retain(|request| {
            self.header
                .pending_requests
                .iter()
                .any(|pending| pending.request_id == request.request_id)
        });
        self.refresh_waiting_status();
    }

    /// Whether the live provider waits on a request. A question answered by
    /// message waits on nobody, so it never holds the chat or its queue.
    pub(super) fn has_live_requests(&self) -> bool {
        self.header
            .pending_requests
            .iter()
            .any(|request| request.answer_by.as_deref() != Some(ANSWER_BY_MESSAGE))
    }

    pub(super) fn refresh_waiting_status(&mut self) {
        if !self.has_live_requests() && self.header.session.status == "waiting" {
            self.set_status(if self.header.session.active_turn_id.is_some() {
                "running"
            } else {
                self.idle_status()
            });
        }
    }
}

/// `ChatRequest.answer_by` of a question answered by a new user message.
pub(super) const ANSWER_BY_MESSAGE: &str = "message";

/// The approvals a redirecting send was based on are no longer the pending
/// ones.
const APPROVALS_CHANGED: &str = "approvalsChanged";

/// Feedback is a short instruction, not a document.
const MAX_APPROVAL_FEEDBACK_BYTES: usize = 16 * 1024;

fn kind_of(request: &ChatRequest) -> RequestKind {
    serde_json::from_value(Value::String(request.kind.clone())).unwrap_or(RequestKind::Unknown)
}

fn native_response(
    row: &ChatRequest,
    request_id: RequestId,
    response: &Value,
) -> HostResult<RuntimeResponse> {
    let kind = kind_of(row);
    match response["type"].as_str().unwrap_or_default() {
        "approval" if is_approval(kind) => {
            let decision = response["decision"].as_str().unwrap_or_default();
            if !row.decisions.iter().any(|offered| offered == decision) {
                return Err(unsupported(format!(
                    "This request does not offer the decision {decision:?}."
                )));
            }
            let decision: ApprovalDecision = serde_json::from_value(Value::String(decision.into()))
                .map_err(|_| unsupported("Unknown approval decision."))?;
            let feedback = match response.get("feedback") {
                None | Some(Value::Null) => None,
                Some(Value::String(text)) => Some(text.trim().to_owned()),
                Some(_) => return Err(HostError::format("feedback must be a string")),
            }
            .filter(|text| !text.is_empty());
            if let Some(text) = &feedback {
                if !row.supports_feedback {
                    return Err(unsupported("This request does not take feedback."));
                }
                if !matches!(
                    decision,
                    ApprovalDecision::Decline | ApprovalDecision::Cancel
                ) {
                    return Err(unsupported("Feedback only goes with a decline."));
                }
                if text.len() > MAX_APPROVAL_FEEDBACK_BYTES {
                    return Err(HostError::format("feedback is too long"));
                }
            }
            Ok(RuntimeResponse::Approval {
                request_id,
                decision,
                updated_input: None,
                feedback,
            })
        }
        "userInput" if kind == RequestKind::ToolUserInput => {
            let answers = response["answers"]
                .as_object()
                .ok_or_else(|| HostError::format("answers must be an object"))?;
            let answers = super::request_answers::validated_answers(&row.questions, answers)?;
            Ok(RuntimeResponse::UserInput {
                request_id,
                answers,
            })
        }
        "elicitation" if kind == RequestKind::McpElicitationApproval => {
            let action: ElicitationAction = serde_json::from_value(response["action"].clone())
                .map_err(|_| HostError::format("action must be accept, decline or cancel"))?;
            Ok(RuntimeResponse::Elicitation {
                request_id,
                action,
                content: response
                    .get("content")
                    .filter(|value| !value.is_null())
                    .cloned(),
            })
        }
        "native"
            if matches!(
                kind,
                RequestKind::DynamicToolCall
                    | RequestKind::AuthTokensRefresh
                    | RequestKind::Unknown
            ) =>
        {
            Ok(RuntimeResponse::Native {
                request_id,
                result: response.get("result").cloned().unwrap_or(Value::Null),
            })
        }
        response_type => Err(unsupported(format!(
            "A {response_type:?} response does not answer a {} request.",
            row.kind
        ))),
    }
}

#[cfg(test)]
mod feedback_tests {
    use super::*;

    fn approval(supports_feedback: bool) -> ChatRequest {
        serde_json::from_value(json!({
            "requestId": "request", "kind": "command_execution_approval",
            "createdAt": "2026-10-25T00:00:00.000Z",
            "decisions": ["accept", "decline", "cancel"],
            "supportsFeedback": supports_feedback,
        }))
        .unwrap()
    }

    fn respond(row: &ChatRequest, response: Value) -> HostResult<RuntimeResponse> {
        native_response(row, RequestId::String("native".into()), &response)
    }

    #[test]
    fn a_decline_carries_trimmed_feedback() {
        let response = respond(
            &approval(true),
            json!({"type": "approval", "decision": "decline", "feedback": "  Use cargo clean.  "}),
        )
        .unwrap();
        assert!(matches!(
            response,
            RuntimeResponse::Approval { feedback: Some(text), .. } if text == "Use cargo clean."
        ));
        let blank = respond(
            &approval(true),
            json!({"type": "approval", "decision": "decline", "feedback": "   "}),
        )
        .unwrap();
        assert!(matches!(
            blank,
            RuntimeResponse::Approval { feedback: None, .. }
        ));
    }

    #[test]
    fn feedback_needs_support_and_a_decline() {
        assert!(respond(
            &approval(false),
            json!({"type": "approval", "decision": "decline", "feedback": "no"}),
        )
        .is_err());
        assert!(respond(
            &approval(true),
            json!({"type": "approval", "decision": "accept", "feedback": "ok"}),
        )
        .is_err());
        assert!(respond(
            &approval(true),
            json!({"type": "approval", "decision": "decline", "feedback": 3}),
        )
        .is_err());
    }
}
