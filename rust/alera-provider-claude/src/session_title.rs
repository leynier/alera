//! The session's native title. Alera names the session with the
//! `rename_session` control so `claude --resume` lists the chat's title, and
//! a `/rename` typed in the chat (`session_title_changed`, then a successful
//! `rename` result) is reported as `nativeTitle` so the chat follows it.

use super::*;
use claude_agent_sdk::Message;

impl ClaudeProvider {
    pub(super) async fn rename_native_session(&mut self, title: &str) -> Result<(), ProviderError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(ProviderError::Validation(
                "a session title must not be empty".into(),
            ));
        }
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("start a Claude session first".into()))?;
        client.rename_session(title).await.map_err(sdk_error)
    }

    /// The rename a `/rename` result confirms, as `thread.metadata.updated`.
    pub(super) fn native_title_event(&mut self, message: &Message) -> Option<ProviderEvent> {
        match message {
            Message::System(system) if system.subtype == "session_title_changed" => {
                self.native_title = system
                    .data
                    .get("title")
                    .or_else(|| system.raw.get("title"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|title| !title.is_empty())
                    .map(str::to_owned);
                None
            }
            Message::Result(result)
                if result.local_command.as_deref() == Some("rename")
                    && !result.is_error
                    && result.subtype == "success" =>
            {
                let title = self.native_title.take()?;
                let payload = json!({ "nativeTitle": title, "nativeTitleSource": "command" });
                Some(self.event(
                    EventKind::ThreadMetadataUpdated,
                    payload.clone(),
                    self.raw("session_title_changed", payload),
                ))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_command_reports_its_title_once_it_succeeds() {
        let mut provider = ClaudeProvider::new(ClaudeProviderConfig::default()).unwrap();
        let changed = Message::from_value(json!({
            "type": "system", "subtype": "session_title_changed", "title": "  Fix login  "
        }));
        assert!(provider.map_message(changed).is_empty());
        let result = Message::from_value(json!({
            "type": "result", "subtype": "success", "is_error": false,
            "session_id": "native", "local_command": "rename"
        }));
        let events = provider.map_message(result);
        let renamed = events
            .iter()
            .find(|event| event.kind == EventKind::ThreadMetadataUpdated)
            .expect("the rename result reports the native title");
        assert_eq!(renamed.payload["nativeTitle"], "Fix login");
        assert_eq!(renamed.payload["nativeTitleSource"], "command");
    }
}
