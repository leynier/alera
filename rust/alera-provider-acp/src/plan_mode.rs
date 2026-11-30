//! Plan turns in the agent's own plan mode, after T3 Code's
//! `configureSession` and `17c837c522`: a plan turn switches the session to
//! the mode whose id names `plan` or `architect` (Copilot advertises URL ids
//! such as `…/session-modes#plan`), remembering the modes it left, and the
//! next default turn restores them. A mode the agent leaves on its own is
//! followed (`5799b8af59`), so a later plan turn enters plan mode again.

use crate::runtime_response::acp_error;
use crate::AcpProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{InteractionMode, ProviderError};
use serde_json::Value;

const MODE_CATEGORIES: &[&str] = &["mode", "collaboration_mode"];

/// ACP v1's `modes` state of a session.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LegacyModes {
    current: Option<String>,
    available: Vec<String>,
}

/// The modes a plan turn left, to restore on the next default turn.
#[derive(Debug, Clone, Default)]
struct SavedModes {
    mode: Option<String>,
    options: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub(crate) struct PlanModes {
    legacy: Option<LegacyModes>,
    saved: Option<SavedModes>,
}

pub(crate) fn is_plan_mode_id(id: &str) -> bool {
    let name = id.rsplit('#').next().unwrap_or(id);
    matches!(name, "plan" | "architect")
}

impl PlanModes {
    /// Reads a session response's `modes`; a new session restores nothing.
    pub(crate) fn start(&mut self, response: &Value) {
        self.saved = None;
        self.legacy = response.get("modes").map(|modes| LegacyModes {
            current: modes
                .get("currentModeId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            available: modes
                .get("availableModes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|mode| mode.get("id").and_then(Value::as_str))
                .map(str::to_owned)
                .collect(),
        });
    }

    fn legacy_plan(&self) -> Option<&str> {
        self.legacy
            .as_ref()?
            .available
            .iter()
            .map(String::as_str)
            .find(|id| is_plan_mode_id(id))
    }
}

/// Mode-like select options: `(id, current value, choices)`.
fn mode_options(options: &[Value]) -> Vec<(String, Option<String>, Vec<String>)> {
    options
        .iter()
        .filter(|option| option.get("type").and_then(Value::as_str) == Some("select"))
        .filter(|option| {
            option
                .get("category")
                .and_then(Value::as_str)
                .is_some_and(|category| MODE_CATEGORIES.contains(&category))
        })
        .filter_map(|option| {
            let id = option.get("id")?.as_str()?.to_owned();
            let current = option
                .get("currentValue")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Some((id, current, choices(option)))
        })
        .collect()
}

fn choices(option: &Value) -> Vec<String> {
    let mut values = Vec::new();
    for entry in option
        .get("options")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(value) = entry.get("value").and_then(Value::as_str) {
            values.push(value.to_owned());
        }
        for nested in entry
            .get("options")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(value) = nested.get("value").and_then(Value::as_str) {
                values.push(value.to_owned());
            }
        }
    }
    values
}

impl<T: JsonTransport> AcpProvider<T> {
    /// Whether the session has a plan mode a plan turn can switch to.
    pub(crate) fn offers_plan_mode(&self) -> bool {
        self.plan_modes.legacy_plan().is_some()
            || mode_options(&self.session_config_options)
                .iter()
                .any(|(_, _, choices)| choices.iter().any(|choice| is_plan_mode_id(choice)))
    }

    /// Whether the session lists the mode `id`, in ACP v1 `modes` or a mode
    /// option, and whether it is the current one.
    pub(crate) fn session_mode(&self, id: &str) -> (bool, bool) {
        let legacy = self.plan_modes.legacy.as_ref();
        let options = mode_options(&self.session_config_options);
        let listed = legacy.is_some_and(|legacy| legacy.available.iter().any(|mode| mode == id))
            || options
                .iter()
                .any(|(_, _, choices)| choices.iter().any(|choice| choice == id));
        let current = legacy.and_then(|legacy| legacy.current.as_deref()) == Some(id)
            || options
                .iter()
                .any(|(_, current, _)| current.as_deref() == Some(id));
        (listed, current)
    }

    /// Follows `current_mode_update`: the session's mode and its mode
    /// options now read `mode`.
    pub(crate) fn follow_mode_update(&mut self, update: &Value) {
        if update.get("sessionUpdate").and_then(Value::as_str) != Some("current_mode_update") {
            return;
        }
        let Some(mode) = update
            .get("currentModeId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|mode| !mode.is_empty())
        else {
            return;
        };
        if let Some(legacy) = self.plan_modes.legacy.as_mut() {
            legacy.current = Some(mode.to_owned());
        }
        for option in &mut self.session_config_options {
            let mode_like = option.get("type").and_then(Value::as_str) == Some("select")
                && option.get("category").and_then(Value::as_str) == Some("mode");
            if mode_like && choices(option).iter().any(|choice| choice == mode) {
                option["currentValue"] = Value::from(mode);
            }
        }
    }

    /// Puts the session in the mode a turn of `mode` runs in.
    pub(crate) async fn apply_interaction_mode(
        &mut self,
        session_id: &str,
        mode: InteractionMode,
    ) -> Result<(), ProviderError> {
        match mode {
            InteractionMode::Plan => self.enter_plan_mode(session_id).await,
            InteractionMode::Default => self.leave_plan_mode(session_id).await,
        }
    }

    async fn enter_plan_mode(&mut self, session_id: &str) -> Result<(), ProviderError> {
        if !self.offers_plan_mode() {
            return Err(ProviderError::Unsupported(
                "This agent has no plan mode to run a plan turn in.".into(),
            ));
        }
        let options = mode_options(&self.session_config_options);
        if self.plan_modes.saved.is_none() {
            self.plan_modes.saved = Some(SavedModes {
                mode: self
                    .plan_modes
                    .legacy
                    .as_ref()
                    .and_then(|legacy| legacy.current.clone()),
                options: options
                    .iter()
                    .filter_map(|(id, current, _)| Some((id.clone(), current.clone()?)))
                    .collect(),
            });
        }
        if let Some(plan) = self.plan_modes.legacy_plan().map(str::to_owned) {
            self.set_legacy_mode(session_id, &plan).await?;
        }
        for (id, current, choices) in options {
            let Some(plan) = choices.into_iter().find(|choice| is_plan_mode_id(choice)) else {
                continue;
            };
            if current.as_deref() != Some(plan.as_str()) {
                self.set_mode_option(session_id, &id, &plan).await?;
            }
        }
        Ok(())
    }

    async fn leave_plan_mode(&mut self, session_id: &str) -> Result<(), ProviderError> {
        let Some(saved) = self.plan_modes.saved.take() else {
            return Ok(());
        };
        if let Some(mode) = saved.mode {
            let available = self
                .plan_modes
                .legacy
                .as_ref()
                .is_some_and(|legacy| legacy.available.contains(&mode));
            if available {
                self.set_legacy_mode(session_id, &mode).await?;
            }
        }
        let options = mode_options(&self.session_config_options);
        for (id, value) in saved.options {
            let restore = options.iter().any(|(option, current, choices)| {
                *option == id
                    && current.as_deref() != Some(value.as_str())
                    && choices.contains(&value)
            });
            if restore {
                self.set_mode_option(session_id, &id, &value).await?;
            }
        }
        Ok(())
    }

    async fn set_legacy_mode(&mut self, session_id: &str, mode: &str) -> Result<(), ProviderError> {
        let legacy = self.plan_modes.legacy.as_ref();
        if legacy.and_then(|legacy| legacy.current.as_deref()) == Some(mode) {
            return Ok(());
        }
        let result = self
            .client
            .set_mode(session_id, mode)
            .await
            .map_err(acp_error)?;
        self.adopt_config_options(&result);
        if let Some(legacy) = self.plan_modes.legacy.as_mut() {
            legacy.current = Some(mode.to_owned());
        }
        Ok(())
    }

    async fn set_mode_option(
        &mut self,
        session_id: &str,
        id: &str,
        value: &str,
    ) -> Result<(), ProviderError> {
        let result = self
            .client
            .set_config_option(session_id, id, Value::from(value))
            .await
            .map_err(acp_error)?;
        self.adopt_config_options(&result);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plan_mode_ids_include_copilot_urls() {
        assert!(is_plan_mode_id("plan"));
        assert!(is_plan_mode_id("architect"));
        assert!(is_plan_mode_id(
            "https://agentclientprotocol.com/protocol/session-modes#plan"
        ));
        assert!(!is_plan_mode_id("planner"));
        assert!(!is_plan_mode_id("https://x/#agent"));
    }

    #[test]
    fn mode_options_read_grouped_choices() {
        let options = [
            json!({"id":"mode","type":"select","category":"mode","currentValue":"agent","options":[
                {"value":"agent"},
                {"group":"g","options":[{"value":"plan"}]},
            ]}),
        ];
        assert_eq!(
            mode_options(&options),
            [(
                "mode".to_owned(),
                Some("agent".to_owned()),
                vec!["agent".to_owned(), "plan".to_owned()]
            )]
        );
        assert!(
            mode_options(&[json!({"id":"model","type":"select","category":"model"})]).is_empty()
        );
    }
}
