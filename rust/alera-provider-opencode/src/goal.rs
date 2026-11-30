//! OpenCode 2's native goals, after T3 Code 0e2841d5a7 and e726a0898a. The
//! server runs `/goal` as one of its commands and reports every change of a
//! session's goal as `rpc.opencode.goal.changed`, which becomes the
//! session's goal. While a goal is active OpenCode starts executions on its
//! own; each one opens an agent-started turn. Pausing or clearing a goal
//! that is not set is a no-op, as it is for Codex.

use crate::provider::{opencode_kind, ActiveTurn, OpenCodeProvider};
use alera_provider_protocol::{
    EventKind, ProviderError, ProviderEvent, ProviderGoal, ProviderGoalStatus, ProviderGoalUpdate,
    RawEvent, SessionStatus,
};
use opencode_agent_sdk::HttpTransport;
use serde_json::{json, Value};

/// `ChatTurn.origin` of a turn OpenCode started for its goal.
const GOAL_CONTINUATION_ORIGIN: &str = "goalContinuation";

/// What OpenCode answers a pause or clear of a session with no goal.
pub(crate) const NO_GOAL_SET: &str = "No goal is set.";

/// A native goal: `null`, or `{objective, status, rounds, reason?}`.
fn native_goal(value: &Value) -> Option<Option<ProviderGoal>> {
    if value.is_null() {
        return Some(None);
    }
    let objective = value
        .get("objective")
        .and_then(Value::as_str)
        .filter(|objective| !objective.is_empty())?;
    let status = match value.get("status").and_then(Value::as_str)? {
        "active" => ProviderGoalStatus::Active,
        "paused" => ProviderGoalStatus::Paused,
        "complete" => ProviderGoalStatus::Complete,
        _ => return None,
    };
    Some(Some(ProviderGoal {
        objective: objective.to_owned(),
        status,
        tokens_used: None,
        token_budget: None,
        time_used_seconds: None,
    }))
}

impl<T: HttpTransport> OpenCodeProvider<T> {
    /// The session's goal from a `rpc.opencode.goal.changed`; an unreadable
    /// goal keeps the last one and stays a native record.
    pub(crate) fn map_goal_changed(
        &mut self,
        props: &Value,
        thread_id: &str,
        raw: Option<RawEvent>,
    ) -> ProviderEvent {
        let decoded = props.get("goal").and_then(native_goal);
        let (kind, payload) = match decoded {
            Some(goal) => {
                self.goal_active = goal
                    .as_ref()
                    .is_some_and(|goal| goal.status == ProviderGoalStatus::Active);
                (
                    EventKind::SessionGoalUpdated,
                    ProviderGoalUpdate { goal }.payload(),
                )
            }
            None => (
                EventKind::Unknown("rpc.opencode.goal.changed".into()),
                props.clone(),
            ),
        };
        let mut event = ProviderEvent::new(
            opencode_kind(),
            self.config.provider_instance_id.clone(),
            thread_id,
            kind,
            payload,
            raw,
        );
        event.turn_id = self.active_turn.as_ref().map(|turn| turn.id.clone());
        event
    }

    /// Opens the turn of an execution OpenCode started for an active goal
    /// while no turn runs; `None` otherwise.
    pub(crate) fn adopt_goal_execution(
        &mut self,
        thread_id: &str,
        raw: &Option<RawEvent>,
    ) -> Result<Option<ProviderEvent>, ProviderError> {
        if !self.goal_active || self.active_turn.is_some() {
            return Ok(None);
        }
        let turn_id = self.next_turn_id();
        self.active_turn = Some(ActiveTurn {
            id: turn_id.clone(),
            native_message_id: None,
            interrupted: false,
            context_overflow: None,
            execution_started: true,
        });
        self.native_parts.start_turn(None);
        let mut payload = json!({ "agentStarted": { "origin": GOAL_CONTINUATION_ORIGIN } });
        if let Some(session) = self.session.as_mut() {
            session.status = SessionStatus::Running;
            session.active_turn_id = Some(turn_id.clone());
            if let Some(model) = &session.model {
                payload["model"] = json!(model);
            }
        }
        let mut event = ProviderEvent::new(
            opencode_kind(),
            self.config.provider_instance_id.clone(),
            thread_id,
            EventKind::TurnStarted,
            payload,
            raw.clone(),
        );
        event.turn_id = Some(turn_id);
        event.provider_refs = Some(Default::default());
        event.validate()?;
        Ok(Some(event))
    }
}

#[cfg(test)]
mod tests {
    use super::native_goal;
    use alera_provider_protocol::ProviderGoalStatus;
    use serde_json::json;

    #[test]
    fn reads_a_native_goal_or_its_absence() {
        let goal = native_goal(&json!({"objective":"ship it","status":"paused","rounds":2}))
            .unwrap()
            .unwrap();
        assert_eq!(goal.objective, "ship it");
        assert_eq!(goal.status, ProviderGoalStatus::Paused);
        assert_eq!(native_goal(&json!(null)), Some(None));
        assert_eq!(native_goal(&json!({"objective":"x","status":"odd"})), None);
        assert_eq!(native_goal(&json!({"status":"active"})), None);
    }
}
