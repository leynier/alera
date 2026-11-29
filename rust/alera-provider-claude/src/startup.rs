//! Starting the Claude Code process for a session, as T3 Code. An
//! initialize that times out on a busy host is retried once with a fresh
//! process (0072f66ec1). Two refusals the CLI explains only on stderr become
//! curated failures: a `--resume` whose conversation is gone (629d5083b7),
//! after which the runtime starts a fresh session with the chat's history,
//! and Full Access refused as root (fd63914c77).

use super::*;

/// Claude Code's answer to a `--resume` whose session store is gone.
const CONVERSATION_NOT_FOUND: &str = "No conversation found with session ID:";
/// Claude Code's refusal of bypass permissions as root.
const ROOT_REFUSAL: &str =
    "--dangerously-skip-permissions cannot be used with root/sudo privileges for security reasons";
pub(crate) const CONVERSATION_GONE_MESSAGE: &str = "Claude Code could not find this conversation to resume. Send the message again to continue in a new Claude session with this chat's history.";
pub(crate) const ROOT_REFUSAL_MESSAGE: &str = "Claude Code exited before it started: it refuses Full Access (--dangerously-skip-permissions) with root or sudo privileges. Choose another approval mode, or run Alera as a regular user.";

impl ClaudeProvider {
    /// Connects a client for [options]: the injected transport once, or a
    /// spawned CLI with one retry after an initialize timeout.
    pub(super) async fn connect_client(
        &mut self,
        options: ClaudeAgentOptions,
    ) -> Result<ClaudeClient, ProviderError> {
        let resumed = options.resume.is_some();
        let result = if let Some(transport) = self.transport.take() {
            match ClaudeClient::with_transport(lifecycle::BoxedTransport(transport), options) {
                Ok(client) => client.initialize().await.map(|_| client),
                Err(error) => Err(error),
            }
        } else {
            match ClaudeClient::connect(options.clone()).await {
                // A busy host can miss the deadline once; a fresh process retries.
                Err(error) if initialize_timed_out(&error) => ClaudeClient::connect(options).await,
                result => result,
            }
        };
        result.map_err(|error| startup_error(error, resumed))
    }
}

fn initialize_timed_out(error: &ClaudeSdkError) -> bool {
    matches!(error, ClaudeSdkError::Timeout { operation, .. } if operation.contains("initialize"))
}

/// The provider error a failed start surfaces as, with the two refusals
/// Claude Code explains on stderr named instead of quoting its output.
pub(crate) fn startup_error(error: ClaudeSdkError, resumed: bool) -> ProviderError {
    let text = error.to_string();
    if text.contains(ROOT_REFUSAL) {
        return ProviderError::Unsupported(ROOT_REFUSAL_MESSAGE.into());
    }
    if resumed && text.contains(CONVERSATION_NOT_FOUND) {
        return ProviderError::InvalidState(CONVERSATION_GONE_MESSAGE.into());
    }
    sdk_error(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_explained_on_stderr_become_curated_failures() {
        let exited = |stderr: &str| {
            ClaudeSdkError::Transport(format!(
                "provider process exited with exit code 1; stderr tail: {stderr:?}"
            ))
        };
        let gone = exited("No conversation found with session ID: abc\n");
        assert!(startup_error(gone.clone(), true)
            .to_string()
            .contains(CONVERSATION_GONE_MESSAGE));
        assert!(!startup_error(gone, false)
            .to_string()
            .contains(CONVERSATION_GONE_MESSAGE));
        let root = exited(&format!("Error: {ROOT_REFUSAL}\n"));
        assert!(startup_error(root, false)
            .to_string()
            .contains(ROOT_REFUSAL_MESSAGE));
        assert!(initialize_timed_out(&ClaudeSdkError::Timeout {
            operation: "control request 'initialize'".into(),
            timeout_ms: 1,
        }));
        assert!(!initialize_timed_out(&ClaudeSdkError::Closed));
    }
}
