//! The chat title and the provider's own session name stay in step: a chat
//! title change names the native session (Claude `rename_session`, Codex
//! `thread/name/set`) so the agent's own resume list shows it, and a rename
//! the agent made itself (`thread.metadata.updated` with `nativeTitle`)
//! retitles the chat. A native rename never replaces a title a person set,
//! unless the person typed it as a command in this chat (Claude `/rename`).

use std::time::Duration;

use alera_provider_protocol::{ProviderError, ProviderEvent};

use super::session::ChatSession;

/// How long a rename may hold the actor before it is retried later.
const NATIVE_TITLE_TIMEOUT: Duration = Duration::from_secs(5);

impl ChatSession {
    /// Names the live native session after the chat. Skips a default title
    /// and a title this provider process already holds; a rename that fails
    /// is sent again at the next chance.
    pub(super) async fn sync_native_title(&mut self) {
        if self.header.title_source == "default" {
            return;
        }
        let title = self.header.title.trim().to_owned();
        if title.is_empty() || self.native_title.as_deref() == Some(title.as_str()) {
            return;
        }
        let Some(provider) = self.provider.as_mut() else {
            return;
        };
        match tokio::time::timeout(NATIVE_TITLE_TIMEOUT, provider.rename_session(&title)).await {
            // An agent that cannot rename is not asked again by this process.
            Ok(Ok(())) | Ok(Err(ProviderError::Unsupported(_))) => {
                self.native_title = Some(title);
            }
            Ok(Err(error)) => {
                tracing::debug!(chat_id = %self.header.chat_id, error = %error, "agent chat native session was not renamed");
                self.native_title = None;
            }
            Err(_) => self.native_title = None,
        }
    }

    /// A rename the agent reported. The native session now holds it.
    pub(super) async fn adopt_native_title(&mut self, event: &ProviderEvent) {
        let Some(title) = event.payload["nativeTitle"]
            .as_str()
            .map(super::ids::one_line_title)
            .filter(|title| !title.is_empty())
        else {
            return;
        };
        self.native_title = Some(title.clone());
        if title == self.header.title || self.header.archived {
            return;
        }
        let by_command = event.payload["nativeTitleSource"].as_str() == Some("command");
        if !by_command && !matches!(self.header.title_source.as_str(), "default" | "derived") {
            return;
        }
        self.abandon_title_job();
        self.header.title_source = if by_command { "user" } else { "derived" }.into();
        self.apply_title(title).await;
    }

    /// Shows `title` on the chat and its tab.
    pub(super) async fn apply_title(&mut self, title: String) {
        if title == self.header.title {
            return;
        }
        self.header.title = title.clone();
        if !self.header.archived {
            if let Ok(Some(workspace_id)) =
                self.deps.tabs.rename_tab(&self.header.tab_id, &title).await
            {
                self.notify_tabs(workspace_id);
            }
        }
        self.notify_chats();
    }
}

#[cfg(test)]
#[path = "session_native_title_tests.rs"]
mod tests;
