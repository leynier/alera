//! A delegated task whose provider refused its model tells the parent which
//! models to retry with (after T3 Code `35b88636d4` and `9c1dfbb5aa`). The
//! catalog is refreshed first, so a model added since it was cached is not
//! offered as missing.

use alera_core::runtime::ChatOrchestrationTask;
use serde_json::Value;

use super::capability_models::shorten_models;
use super::service::ChatOrchestrationService;

/// Words a provider's error uses when it refuses a model.
const REFUSALS: &[&str] = &[
    "not found",
    "not exist",
    "unknown",
    "invalid",
    "not available",
    "unavailable",
    "not supported",
    "unsupported",
    "no access",
    "not allowed",
    "does not have access",
];

/// Whether `error` reads like a provider refusing a model.
pub(super) fn reads_as_model_refusal(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("model") && REFUSALS.iter().any(|refusal| error.contains(refusal))
}

impl ChatOrchestrationService {
    /// `error`, followed by the models the task's provider offers when the
    /// error reads like a refusal of the model the task asked for.
    pub(super) async fn with_model_refusal_hint(
        &self,
        task: &ChatOrchestrationTask,
        error: Option<String>,
    ) -> Option<String> {
        let message = error.as_deref()?;
        let options = task.launch_options.as_ref();
        let model = options.and_then(|options| options["model"].as_str());
        let instance = options.and_then(|options| options["providerInstanceId"].as_str());
        let (Some(model), Some(instance)) = (model, instance) else {
            return error;
        };
        if !reads_as_model_refusal(message) {
            return error;
        }
        let Some(offered) = self
            .offered_models(task, instance)
            .await
            .filter(|offered| !offered.is_empty() && !offered.iter().any(|id| id == model))
        else {
            return error;
        };
        Some(format!(
            "{message}\n\nThe model {model} is not among the models {instance} offers: {}. Check chat_capabilities and delegate again with one of them.",
            offered.join(", ")
        ))
    }

    /// The model ids `chat_capabilities` would list for `instance`, from a
    /// refreshed catalog.
    async fn offered_models(
        &self,
        task: &ChatOrchestrationTask,
        instance: &str,
    ) -> Option<Vec<String>> {
        let mut catalog = self
            .runtime
            .providers_for_host(task.workspace_id.as_deref(), task.host_id.as_deref(), true)
            .await
            .ok()?;
        let preferences = self
            .store
            .agent_chat_preferences()
            .await
            .unwrap_or(Value::Null);
        let providers = catalog.get_mut("providers")?.as_array_mut()?;
        shorten_models(providers, &preferences, None, None);
        let provider = providers
            .iter()
            .find(|provider| provider["providerInstanceId"] == instance)?;
        Some(
            provider["models"]
                .as_array()?
                .iter()
                .filter_map(|model| model.get("id").and_then(Value::as_str))
                .map(ToOwned::to_owned)
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::reads_as_model_refusal;

    #[test]
    fn model_refusals_are_told_from_other_failures() {
        assert!(reads_as_model_refusal(
            "The model `gpt-9` does not exist or you do not have access to it."
        ));
        assert!(reads_as_model_refusal("Unknown model: claude-x"));
        assert!(!reads_as_model_refusal("The tests failed."));
        assert!(!reads_as_model_refusal("Model output was empty."));
    }
}
