//! Steering a running ACP turn, after T3 Code `f82162f033`, `cfd24da4a7`
//! and `e24f0c7154`. `agy acp` 1.5.0 reads a prompt sent mid-turn as a steer
//! (the 1.4 harness queued it), and Grok queues `_x.ai/interject` into the
//! running turn. Neither cancels the turn, so its subagents and running tools
//! keep going.

use crate::config::AcpFlavor;
use crate::runtime_response::acp_error;
use crate::AcpProvider;
use alera_agent_transport::JsonTransport;
use alera_provider_protocol::{ProviderError, TurnInput};
use serde_json::{json, Value};

/// `agy acp` steers a running turn with the next prompt from this release.
const PROMPT_STEERING_RELEASE: [u64; 3] = [1, 5, 0];
const XAI_INTERJECT_METHOD: &str = "_x.ai/interject";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Steering {
    /// A second `session/prompt` carries the running turn on.
    Prompt,
    /// x.ai `_x.ai/interject` joins the running prompt.
    Interject,
}

/// The `major.minor.patch` an agent reports, also as `v1.5.0` or the 1.4
/// server's `agy_acp_server_1.4.3`.
pub fn parse_agent_release(version: &str) -> Option<[u64; 3]> {
    let version = version.trim();
    let version = version
        .strip_prefix("agy_acp_server_")
        .or_else(|| version.strip_prefix('v'))
        .unwrap_or(version);
    let mut parts = version.splitn(3, '.');
    let mut release = [0; 3];
    for slot in &mut release {
        let part = parts.next()?;
        let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return None;
        }
        *slot = digits.parse().ok()?;
    }
    Some(release)
}

impl<T: JsonTransport> AcpProvider<T> {
    /// The version in `initialize`'s `agentInfo`, once initialized.
    pub fn agent_version(&self) -> Option<&str> {
        self.client
            .initialized()?
            .raw
            .pointer("/agentInfo/version")
            .and_then(Value::as_str)
    }

    /// Refuses an agent older than the flavor's minimum release.
    pub(crate) fn refuse_old_release(&self) -> Result<(), ProviderError> {
        let (Some((minimum, message)), Some(version)) =
            (&self.config.minimum_release, self.agent_version())
        else {
            return Ok(());
        };
        match parse_agent_release(version) {
            Some(release) if release < *minimum => Err(ProviderError::Unsupported(
                message.replace("{version}", version),
            )),
            _ => Ok(()),
        }
    }

    pub(crate) fn steering(&self) -> Option<Steering> {
        match self.config.flavor {
            AcpFlavor::Grok => Some(Steering::Interject),
            AcpFlavor::Antigravity => self
                .agent_version()
                .and_then(parse_agent_release)
                .filter(|release| *release >= PROMPT_STEERING_RELEASE)
                .map(|_| Steering::Prompt),
            AcpFlavor::Generic | AcpFlavor::Registry => None,
        }
    }

    pub(crate) async fn steer_native(
        &mut self,
        input: TurnInput,
        expected_turn_id: &str,
    ) -> Result<(), ProviderError> {
        input.validate()?;
        self.ensure_open()?;
        let steering = self
            .steering()
            .ok_or_else(|| ProviderError::Unsupported("native turn steering".into()))?;
        let session = self
            .session
            .clone()
            .ok_or_else(|| ProviderError::InvalidState("start an ACP session first".into()))?;
        if session.thread_id != input.thread_id {
            return Err(ProviderError::InvalidState(
                "steer threadId does not match active ACP session".into(),
            ));
        }
        if session.active_turn_id.as_deref() != Some(expected_turn_id) {
            return Err(ProviderError::InvalidState(
                "The turn to steer is no longer running.".into(),
            ));
        }
        if input.model.is_some() || !input.options.is_empty() {
            return Err(ProviderError::Unsupported(
                "Steering cannot change the running turn's model or options.".into(),
            ));
        }
        let prompt = crate::attachments::prompt_blocks(&input, self.prompt_capabilities()).await?;
        match steering {
            Steering::Prompt => {
                let id = self
                    .client
                    .begin_prompt_with_meta(&session.native_thread_id, prompt, None)
                    .await
                    .map_err(acp_error)?;
                // The turn now ends with the steer's response; the earlier
                // prompt's response no longer matches and is ignored.
                self.prompt_id = Some(id);
                Ok(())
            }
            Steering::Interject => {
                let mut params =
                    json!({"sessionId": session.native_thread_id, "text": input.input});
                let images: Vec<Value> = prompt
                    .into_iter()
                    .filter(|block| block.get("type").and_then(Value::as_str) == Some("image"))
                    .collect();
                if !images.is_empty() {
                    params["content"] = Value::Array(images);
                }
                let result = self
                    .client
                    .request(XAI_INTERJECT_METHOD, params)
                    .await
                    .map_err(acp_error)?;
                if result.get("status").and_then(Value::as_str) == Some("queued") {
                    Ok(())
                } else {
                    Err(ProviderError::Protocol(
                        "Grok did not queue the interjection.".into(),
                    ))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_agent_release;

    #[test]
    fn agent_releases_parse_with_their_prefixes() {
        assert_eq!(parse_agent_release("1.5.20"), Some([1, 5, 20]));
        assert_eq!(parse_agent_release("v1.5.0-rc.1"), Some([1, 5, 0]));
        assert_eq!(parse_agent_release("agy_acp_server_1.4.3"), Some([1, 4, 3]));
        assert_eq!(parse_agent_release("1.5"), None);
        assert_eq!(parse_agent_release("dev"), None);
    }
}
