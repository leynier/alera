//! The session actor's copy of the stored snapshot header (everything but
//! items). Each commit sends the new header and a delta computed by diffing
//! it against the last committed one, so the delta always explains exactly
//! what changed, which the store verifies.

use alera_provider_protocol::{ProviderGoal, ProviderSlashCommand};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::wire::{json, ChatRequest, ChatTurn, QueueEntry};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SessionView {
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_effort: Option<String>,
    pub runtime_mode: String,
    pub interaction_mode: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub generation: i64,
    #[serde(default = "empty_object")]
    pub capabilities: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// The slash commands the live provider advertised, kept across restarts
    /// so the composer lists them before the provider reports again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<ProviderSlashCommand>,
    /// The goal the agent keeps working toward (Codex `/goal`), as it last
    /// reported it; absent when none is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<ProviderGoal>,
    /// The Stop that reached the running turn (`agentChatForceStopV1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<super::session_stop::StopView>,
    /// The step the provider reports while a session or turn starts, such as
    /// `mcp` or `resume`; absent once it waits on none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub startup_phase: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Header {
    pub chat_id: String,
    pub workspace_id: String,
    pub tab_id: String,
    pub provider_instance_id: String,
    pub provider: String,
    #[serde(default)]
    pub title: String,
    #[serde(
        default = "default_title_source",
        skip_serializing_if = "legacy_title_source"
    )]
    pub title_source: String,
    /// The AI title job of this chat (`agentChatTitleGenerationV1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_generation: Option<TitleGeneration>,
    pub cursor: i64,
    pub session: SessionView,
    #[serde(default)]
    pub turns: Vec<ChatTurn>,
    #[serde(default)]
    pub pending_requests: Vec<ChatRequest>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<Value>,
    #[serde(default)]
    pub queue: Vec<QueueEntry>,
    #[serde(default)]
    pub archived: bool,
    /// Safe lineage projected from host metadata (`originKind`,
    /// `parentChatId`, ...); the metadata itself never leaves the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lineage: Option<Value>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Where a chat's AI title job stands. `generating` is never restored after
/// a restart: the job it names ran in the process that stopped.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TitleGeneration {
    /// `idle`, `generating` or `failed`.
    pub status: String,
    /// `auto` for the first-turn title, `regenerate` when someone asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    /// A person asked for this job, so it may replace a title they set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub replace_user_title: bool,
    /// The one automatic attempt already ran (or was declined).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_attempted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

impl TitleGeneration {
    pub(crate) fn is_generating(&self) -> bool {
        self.status == "generating"
    }
}

fn default_title_source() -> String {
    "legacy".into()
}

fn legacy_title_source(source: &String) -> bool {
    source == "legacy"
}

impl Header {
    /// Parses a stored snapshot, dropping the item page a read attaches.
    pub(crate) fn from_snapshot(mut snapshot: Value) -> Result<Self, String> {
        if let Some(object) = snapshot.as_object_mut() {
            object.remove("items");
            object.remove("historyBefore");
            for key in ["provider", "providerInstanceId"] {
                if object.get(key) == Some(&Value::Null) {
                    object.insert(
                        key.into(),
                        Value::String(alera_core::runtime::AGENT_CHAT_UNSELECTED_PROVIDER.into()),
                    );
                }
            }
        }
        serde_json::from_value(snapshot).map_err(|error| format!("chat header: {error}"))
    }

    pub(crate) fn to_snapshot(&self) -> Value {
        let mut value = json(self);
        if self.provider == alera_core::runtime::AGENT_CHAT_UNSELECTED_PROVIDER {
            value["provider"] = Value::Null;
            value["providerInstanceId"] = Value::Null;
        }
        value["items"] = Value::Array(Vec::new());
        value
    }

    pub(crate) fn turn_mut(&mut self, turn_id: &str) -> Option<&mut ChatTurn> {
        self.turns.iter_mut().find(|turn| turn.turn_id == turn_id)
    }

    pub(crate) fn upsert_turn(&mut self, turn: ChatTurn) {
        match self.turn_mut(&turn.turn_id) {
            Some(existing) => *existing = turn,
            None => self.turns.push(turn),
        }
    }
}

/// Header fields of the delta from `old` to `new`.
pub(crate) fn header_delta(old: &Header, new: &Header) -> Map<String, Value> {
    let mut delta = Map::new();
    if old.extra.get("pendingMergeBacks") != new.extra.get("pendingMergeBacks") {
        delta.insert(
            "pendingMergeBacks".into(),
            new.extra
                .get("pendingMergeBacks")
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    if old
        .extra
        .get(alera_core::runtime::AGENT_CHAT_TURN_NOTES_KEY)
        != new
            .extra
            .get(alera_core::runtime::AGENT_CHAT_TURN_NOTES_KEY)
    {
        delta.insert(
            alera_core::runtime::AGENT_CHAT_TURN_NOTES_KEY.into(),
            new.extra
                .get(alera_core::runtime::AGENT_CHAT_TURN_NOTES_KEY)
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    if old.extra.get("contextTransfers") != new.extra.get("contextTransfers") {
        delta.insert(
            "contextTransfers".into(),
            new.extra
                .get("contextTransfers")
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    if old.extra.get("pendingNativeOperation") != new.extra.get("pendingNativeOperation") {
        delta.insert(
            "pendingNativeOperation".into(),
            new.extra
                .get("pendingNativeOperation")
                .cloned()
                .unwrap_or(Value::Null),
        );
    }
    if old.session != new.session {
        delta.insert("session".into(), json(&new.session));
    }
    if old.pending_requests != new.pending_requests {
        delta.insert("requests".into(), json(&new.pending_requests));
    }
    if old.title != new.title {
        delta.insert("title".into(), Value::String(new.title.clone()));
    }
    if old.title_source != new.title_source {
        delta.insert(
            "titleSource".into(),
            Value::String(new.title_source.clone()),
        );
    }
    if old.title_generation != new.title_generation {
        delta.insert(
            "titleGeneration".into(),
            new.title_generation
                .as_ref()
                .map(json)
                .unwrap_or(Value::Null),
        );
    }
    if old.usage != new.usage {
        delta.insert("usage".into(), new.usage.clone().unwrap_or(Value::Null));
    }
    if old.recovery != new.recovery {
        delta.insert(
            "recovery".into(),
            new.recovery.clone().unwrap_or(Value::Null),
        );
    }
    if old.provider != new.provider || old.provider_instance_id != new.provider_instance_id {
        delta.insert("provider".into(), Value::String(new.provider.clone()));
        delta.insert(
            "providerInstanceId".into(),
            Value::String(new.provider_instance_id.clone()),
        );
    }
    let changed_turns: Vec<&ChatTurn> = new
        .turns
        .iter()
        .filter(|turn| !old.turns.contains(turn))
        .collect();
    if !changed_turns.is_empty() {
        delta.insert("turns".into(), json(&changed_turns));
    }
    if old.queue != new.queue {
        delta.insert("queue".into(), json(&new.queue));
    }
    if old.archived != new.archived {
        delta.insert("archived".into(), Value::Bool(new.archived));
    }
    if old.lineage != new.lineage {
        delta.insert("lineage".into(), new.lineage.clone().unwrap_or(Value::Null));
    }
    if old.tab_id != new.tab_id {
        delta.insert("tabId".into(), Value::String(new.tab_id.clone()));
    }
    delta
}

/// The lineage a client may see, taken from explicit metadata keys only.
pub(crate) fn lineage_from_metadata(metadata: Option<&Value>) -> Option<Value> {
    let metadata = metadata?.as_object()?;
    let mut lineage = Map::new();
    for key in [
        "originKind",
        "parentChatId",
        "runId",
        "taskId",
        "createdByChatId",
        "forkedFromChatId",
        "forkedFromTurnId",
    ] {
        if let Some(Value::String(value)) = metadata.get(key) {
            lineage.insert(key.into(), Value::String(value.chars().take(256).collect()));
        }
    }
    (!lineage.is_empty()).then_some(Value::Object(lineage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn header() -> Header {
        Header::from_snapshot(json!({
            "chatId": "c", "workspaceId": "w", "tabId": "t",
            "providerInstanceId": "codex", "provider": "codex", "cursor": 0,
            "session": {"status": "stopped", "runtimeMode": "approval-required", "interactionMode": "default"},
            "items": [{"itemId": "x"}],
        }))
        .unwrap()
    }

    #[test]
    fn diff_names_only_what_changed() {
        let old = header();
        assert!(!old.extra.contains_key("items"));
        let mut new = old.clone();
        new.title = "Renamed".into();
        new.recovery = None;
        new.archived = true;
        let delta = header_delta(&old, &new);
        assert_eq!(delta.len(), 2);
        assert_eq!(delta["title"], "Renamed");
        assert_eq!(delta["archived"], true);
    }

    #[test]
    fn cleared_recovery_is_sent_as_null() {
        let mut old = header();
        old.recovery = Some(json!({"kind": "resumable"}));
        let new = header();
        assert_eq!(header_delta(&old, &new)["recovery"], Value::Null);
    }

    #[test]
    fn native_operation_projection_clear_is_explicit() {
        let mut old = header();
        old.extra.insert(
            "pendingNativeOperation".into(),
            json!({"operationId":"op","state":"uncertain","kind":"rewind"}),
        );
        let new = header();
        assert_eq!(
            header_delta(&old, &new)["pendingNativeOperation"],
            Value::Null
        );
        assert!(!header_delta(&new, &new).contains_key("pendingNativeOperation"));
    }

    #[test]
    fn lineage_projects_only_named_string_keys() {
        let lineage = lineage_from_metadata(Some(&json!({
            "parentChatId": "p", "token": "secret", "runId": 4
        })))
        .unwrap();
        assert_eq!(lineage, json!({"parentChatId": "p"}));
    }
}
