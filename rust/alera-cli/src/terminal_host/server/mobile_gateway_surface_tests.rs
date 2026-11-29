use super::*;

#[cfg(test)]
mod prompt_workspace_surface_tests {
    /// The phone's New Workspace from Prompt delegates to the runtime service
    /// once the hello list names it.
    #[test]
    fn mobile_may_run_new_workspace_from_prompt_on_the_runtime() {
        assert!(super::MOBILE_HELLO_CAPABILITIES.contains(&"promptWorkspaceServiceV1"));
        for request in [
            "workspace.promptStart.start",
            "workspace.promptStart.get",
            "workspace.promptStart.list",
            "workspace.promptStart.cancel",
            "workspace.promptStart.retryLaunch",
        ] {
            assert!(super::mobile_request_allowed(request), "{request}");
        }
    }
}

#[cfg(test)]
mod relay_renewal_tests {
    #[test]
    fn disabling_renewal_preserves_all_other_mobile_capabilities() {
        let enabled = super::mobile_hello_capabilities(true);
        let disabled = super::mobile_hello_capabilities(false);
        assert!(enabled.contains(&"relayAuthorizationRenewalV1"));
        assert!(!disabled.contains(&"relayAuthorizationRenewalV1"));
        assert_eq!(enabled.len(), disabled.len() + 1);
    }
}

#[cfg(test)]
mod mcp_sign_in_surface_tests {
    /// A phone starts an MCP sign-in and pastes its callback address back.
    #[test]
    fn mobile_may_start_and_finish_an_mcp_sign_in() {
        for capability in ["agentChatMcpSignInV1", "agentChatMcpSignInCompleteV1"] {
            assert!(super::MOBILE_HELLO_CAPABILITIES.contains(&capability));
        }
        assert!(super::mobile_request_allowed("agentChat.mcpSignIn"));
        assert!(super::mobile_request_allowed(
            "agentChat.mcpSignIn.complete"
        ));
    }

    /// The automation verbs moved to their own list stay admitted.
    #[test]
    fn mobile_may_still_manage_automations() {
        for request in [
            "automation.create",
            "automation.runNow",
            "automation.cancel",
        ] {
            assert!(super::mobile_request_allowed(request), "{request}");
        }
        assert!(!super::mobile_request_allowed("automation.unknown"));
    }
}
