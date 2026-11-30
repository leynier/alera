//! Launch permission modes Claude's settings forbid, as T3 Code. A launch
//! that asks for `bypassPermissions` while Claude's settings disable it
//! steps down to `auto`, or to `default` when auto is disabled too. Alera's
//! Auto is Claude's own `auto` mode; where `disableAutoMode` turns it off it
//! runs as `default` (Ask For Approval). Either says so once in a notice.
//! The session is never refused: the CLI enforces the settings anyway, and
//! the catalog marks Auto unavailable for the cwd.

use super::*;
use crate::claude_settings::{auto_mode_limit, bypass_availability, AutoModeLimit};
use crate::skills::SkillEnvironment;

pub(crate) const BYPASS_STEP_DOWN_NOTICE: &str =
    "Alera could not confirm Claude bypass permissions here, so Full Access is running with approval checks.";

const BYPASS: &str = "bypassPermissions";
const AUTO: &str = "auto";
const DEFAULT: &str = "default";

/// What a thread shows when it asked for Auto and Claude is not running in
/// it, T3 Code's `claudeAutoModeUnavailableNotice`. The consequence and the
/// reason come first because the row shows one line.
pub(crate) fn auto_unavailable_notice(limit: Option<AutoModeLimit>) -> String {
    let switch_mode = "Switch this chat to Ask For Approval or Accept Edits";
    match limit {
        Some(AutoModeLimit::ManagedSettings) => format!(
            "Asking about each action: your organization's Claude settings turn auto mode off. {switch_mode}."
        ),
        Some(AutoModeLimit::UserSettings) => format!(
            "Asking about each action: your Claude settings turn auto mode off. {switch_mode}, or change the setting."
        ),
        Some(AutoModeLimit::ProjectSettings) => format!(
            "Asking about each action: this project's Claude settings turn auto mode off. {switch_mode}, or change the setting."
        ),
        None => format!(
            "Asking about each action: Claude's auto mode is unavailable here, and Claude did not say why. Some models have none. {switch_mode}, or try another model."
        ),
    }
}

/// A launch mode the settings forbid, and what it stepped down from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepDown {
    Bypass,
    Auto(Option<AutoModeLimit>),
}

/// Steps a launch that asks for bypass or auto down when the settings
/// disable it. Returns what it stepped down from.
pub(crate) fn step_down(options: &mut ClaudeAgentOptions) -> Option<StepDown> {
    let requested = options.permission_mode.as_deref();
    if !matches!(requested, Some(BYPASS | AUTO)) {
        return None;
    }
    let environment = SkillEnvironment::new(options, options.cwd.as_deref());
    let sources = options.setting_sources.as_deref();
    if requested == Some(AUTO) {
        let limit = auto_mode_limit(&environment, sources)?;
        options.permission_mode = Some(DEFAULT.into());
        return Some(StepDown::Auto(Some(limit)));
    }
    let availability = bypass_availability(&environment, sources);
    if !availability.bypass_disabled {
        return None;
    }
    let mode = if availability.auto_disabled {
        DEFAULT
    } else {
        AUTO
    };
    options.permission_mode = Some(mode.into());
    Some(StepDown::Bypass)
}

/// The launch permission mode, which default turns return to after a plan
/// turn, and whether a step-down still needs its notice.
#[derive(Debug, Default)]
pub(crate) struct LaunchPermission {
    base_mode: Option<String>,
    requested_bypass: bool,
    requested_auto: bool,
    auto_limit: Option<AutoModeLimit>,
    init_seen: bool,
    notice_pending: bool,
    announced: bool,
}

impl LaunchPermission {
    pub(crate) fn new(
        options: &ClaudeAgentOptions,
        plan_at_start: bool,
        stepped_down: Option<StepDown>,
    ) -> Self {
        let mode = options.permission_mode.clone();
        let auto_limit = match stepped_down {
            Some(StepDown::Auto(limit)) => limit,
            _ => None,
        };
        Self {
            requested_bypass: stepped_down == Some(StepDown::Bypass)
                || mode.as_deref() == Some(BYPASS),
            requested_auto: matches!(stepped_down, Some(StepDown::Auto(_)))
                || mode.as_deref() == Some(AUTO),
            auto_limit,
            base_mode: if plan_at_start {
                Some(DEFAULT.into())
            } else {
                mode
            },
            notice_pending: stepped_down.is_some(),
            ..Self::default()
        }
    }

    pub(crate) fn base_mode(&self) -> &str {
        self.base_mode.as_deref().unwrap_or(DEFAULT)
    }

    fn fall_back_to_default(&mut self) {
        self.base_mode = Some(DEFAULT.into());
        self.notice_pending = (self.requested_bypass || self.requested_auto) && !self.announced;
    }

    /// Adopts the mode `system/init` reports: the first report, and any
    /// later one that shows the CLI refused bypass or auto. Returns whether
    /// a notice is now due.
    pub(crate) fn adopt_reported(&mut self, reported: &str, plan_active: bool) -> bool {
        let known = matches!(
            reported,
            DEFAULT | "acceptEdits" | BYPASS | "dontAsk" | AUTO
        );
        if plan_active || !known {
            return false;
        }
        let first = !std::mem::replace(&mut self.init_seen, true);
        let base = self.base_mode();
        let refused = (base == BYPASS || base == AUTO) && reported != base;
        if first || refused {
            self.base_mode = Some(reported.to_owned());
        }
        if refused && (self.requested_bypass || self.requested_auto) && !self.announced {
            self.notice_pending = true;
        }
        self.notice_pending
    }

    fn take_notice(&mut self) -> bool {
        let pending = std::mem::take(&mut self.notice_pending);
        if pending {
            self.announced = true;
        }
        pending
    }

    /// The notice and the mode it was asked for: bypass when Full Access
    /// was, else auto.
    fn notice(&self) -> (String, &'static str) {
        if self.requested_bypass {
            (BYPASS_STEP_DOWN_NOTICE.into(), BYPASS)
        } else {
            (auto_unavailable_notice(self.auto_limit), AUTO)
        }
    }
}

impl ClaudeProvider {
    fn permission_notice(&mut self) -> Option<ProviderEvent> {
        if !self.permission.take_notice() {
            return None;
        }
        let (message, requested) = self.permission.notice();
        let payload = json!({
            "message": message,
            "detail": {
                "requestedPermissionMode": requested,
                "permissionMode": self.permission.base_mode(),
            },
        });
        Some(self.event(
            EventKind::RuntimeWarning,
            payload.clone(),
            self.raw_from(PERMISSION_SOURCE, "permission_mode", payload),
        ))
    }

    pub(super) fn queue_permission_notice(&mut self) {
        if let Some(event) = self.permission_notice() {
            self.queue(event);
        }
    }

    /// Returns a default turn to the launch mode. When the CLI refuses a
    /// bypass or auto mode the settings now forbid, the turn runs in
    /// `default` with a notice instead of failing.
    pub(super) async fn restore_launch_permission_mode(&mut self) -> Result<(), ProviderError> {
        let base = self.permission.base_mode().to_owned();
        let client = self
            .client
            .as_ref()
            .ok_or_else(|| ProviderError::InvalidState("session client is unavailable".into()))?;
        match client.set_permission_mode(&base).await {
            Ok(_) => Ok(()),
            Err(_) if matches!(base.as_str(), BYPASS | AUTO) => {
                client
                    .set_permission_mode(DEFAULT)
                    .await
                    .map_err(sdk_error)?;
                self.permission.fall_back_to_default();
                Ok(())
            }
            Err(error) => Err(sdk_error(error)),
        }
    }

    pub(super) fn adopt_reported_permission_mode(
        &mut self,
        payload: &Value,
    ) -> Option<ProviderEvent> {
        let reported = payload.get("permissionMode").and_then(Value::as_str)?;
        let plan_active = self.plan_interaction.load(Ordering::SeqCst);
        if !self.permission.adopt_reported(reported, plan_active) {
            return None;
        }
        self.permission_notice()
    }
}

#[cfg(test)]
#[path = "permission_mode_tests.rs"]
mod tests;
