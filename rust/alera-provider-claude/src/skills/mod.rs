//! Claude Code skills: discovering them on disk and dispatching `$name`
//! mentions as the `/name` commands the CLI expands.

mod discovery;
mod dispatch;
mod environment;
mod frontmatter;
mod inline_plugins;
mod lenient_json;
mod paths;
mod plugins;
mod settings;

pub(crate) use discovery::discover;
pub use discovery::discover_skills;
pub use dispatch::{
    claude_user_message_content, claude_user_message_content_from, plan_claude_skill_dispatch,
    plan_claude_skill_dispatch_from, user_invocable_skills, ClaudeSkillDispatch,
};
pub(crate) use environment::SkillEnvironment;
pub(crate) use lenient_json::parse_lenient_json;
pub(crate) use paths::read_text;
pub(crate) use settings::{managed_settings_path, settings_paths};
