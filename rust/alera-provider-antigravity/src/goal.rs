//! agy's native `/goal`, after T3 Code `4099e62767` and `34ebf307f7`. When the
//! session offers a `goal` command, `/goal <objective>` runs as agy's goal and
//! shows as the session's goal for as long as the prompt that set it runs;
//! ACP reports no goal state, so the goal ends with that turn. agy has no
//! goal controls, so showing, pausing, resuming and clearing are refused with
//! what to do instead.

use alera_provider_protocol::{
    parse_goal_command, EventKind, GoalCommand, ProviderError, ProviderEvent, ProviderGoal,
    ProviderGoalStatus, ProviderGoalUpdate, ProviderSlashCommandsUpdate, TurnInput,
};

pub(crate) const UNSUPPORTED_GOAL_CONTROL: &str = "Antigravity accepts /goal followed by an objective. Interrupt the running turn, then ask Antigravity to stop the current goal.";

#[derive(Debug, Default)]
pub(crate) struct NativeGoal {
    offered: bool,
    /// The objective a sent `/goal` set, and the turn it runs in.
    running: Option<(String, String)>,
}

impl NativeGoal {
    /// The objective `input` sets, or the refusal of a goal control. Other
    /// input, and any `/goal` while agy offers none, is a plain prompt.
    pub(crate) fn admit(&self, input: &TurnInput) -> Result<Option<String>, ProviderError> {
        if !self.offered {
            return Ok(None);
        }
        match parse_goal_command(&input.input, !input.attachments.is_empty()) {
            Some(GoalCommand::Set(objective)) => Ok(Some(objective)),
            Some(_) => Err(ProviderError::Unsupported(UNSUPPORTED_GOAL_CONTROL.into())),
            None => Ok(None),
        }
    }

    /// The goal update for a goal turn that started.
    pub(crate) fn started(&mut self, objective: String, turn_id: &str) -> ProviderGoalUpdate {
        self.running = Some((objective.clone(), turn_id.to_owned()));
        ProviderGoalUpdate {
            goal: Some(ProviderGoal {
                objective,
                status: ProviderGoalStatus::Active,
                tokens_used: None,
                token_budget: None,
                time_used_seconds: None,
            }),
        }
    }

    /// Follows the offered commands, and returns the goal update that ends
    /// the goal when its turn ends.
    pub(crate) fn observe(&mut self, event: &ProviderEvent) -> Option<ProviderGoalUpdate> {
        match &event.kind {
            EventKind::SessionCommandsUpdated => {
                if let Ok(update) =
                    serde_json::from_value::<ProviderSlashCommandsUpdate>(event.payload.clone())
                {
                    self.offered = update
                        .commands
                        .iter()
                        .any(|command| command.name.eq_ignore_ascii_case("goal"));
                }
                None
            }
            EventKind::TurnCompleted | EventKind::TurnAborted => {
                let ended = self.running.as_ref().is_some_and(|(_, turn)| {
                    event.turn_id.as_deref().is_none_or(|ended| ended == turn)
                });
                ended.then(|| {
                    self.running = None;
                    ProviderGoalUpdate { goal: None }
                })
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alera_provider_protocol::ProviderKind;
    use serde_json::json;

    fn event(kind: EventKind, payload: serde_json::Value) -> ProviderEvent {
        ProviderEvent::new(
            ProviderKind::Other("antigravity".into()),
            "agy",
            "thread",
            kind,
            payload,
            None,
        )
    }

    #[test]
    fn a_goal_runs_while_its_turn_runs_and_controls_are_refused() {
        let mut goal = NativeGoal::default();
        let set = TurnInput::text("thread", "/goal all tests pass");
        assert_eq!(goal.admit(&set).unwrap(), None, "not offered yet");
        goal.observe(&event(
            EventKind::SessionCommandsUpdated,
            json!({"commands":[{"name":"goal"}]}),
        ));
        assert_eq!(goal.admit(&set).unwrap().as_deref(), Some("all tests pass"));
        for control in ["/goal", "/goal pause", "/goal resume", "/goal clear"] {
            let Err(ProviderError::Unsupported(message)) =
                goal.admit(&TurnInput::text("thread", control))
            else {
                panic!("{control} is refused");
            };
            assert_eq!(message, UNSUPPORTED_GOAL_CONTROL);
        }
        assert_eq!(
            goal.admit(&TurnInput::text("thread", "hello")).unwrap(),
            None
        );
        let started = goal.started("all tests pass".into(), "turn:1");
        assert_eq!(started.goal.unwrap().status, ProviderGoalStatus::Active);
        let mut other = event(EventKind::TurnCompleted, json!({"state":"completed"}));
        other.turn_id = Some("turn:0".into());
        assert!(goal.observe(&other).is_none());
        other.turn_id = Some("turn:1".into());
        assert_eq!(goal.observe(&other).unwrap().goal, None);
        assert!(goal.observe(&other).is_none());
    }
}
