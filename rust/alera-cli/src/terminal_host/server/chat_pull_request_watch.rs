//! Runs the pull request watches of agent chats on the 30 s watch tick
//! (`chatOrchestrationPullRequestsV1`). Each watched pull request is read in
//! its chat's workspace repository; the news of one pass is delivered into
//! each chat as one message with `origin.kind = pullRequestWatch`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use alera_core::runtime::{AgentChatPullRequest, RuntimeStore};
use serde_json::{json, Value};

use super::agent_chat_runtime::commands::{CallerCtx, SendInput};
use super::agent_chat_runtime::AgentChatRuntime;
use super::chat_orchestration::pull_requests::parse_pull_request_url;
use super::chat_pull_request_notices::{combine_notices, step, ReadFailure};
use super::pull_request_forges::ForgeKind;
use super::ServerActor;

impl ServerActor {
    /// Starts one pass over the watched chat pull requests unless one runs.
    pub(super) fn poll_chat_pull_request_watches(&mut self, running: &Arc<AtomicBool>) {
        let Some(runtime) = self.agent_chat_runtime.clone() else {
            return;
        };
        if running.swap(true, Ordering::AcqRel) {
            return;
        }
        let store = self.runtime_store.clone();
        let running = running.clone();
        tokio::spawn(async move {
            poll(&store, &runtime).await;
            running.store(false, Ordering::Release);
        });
    }
}

/// One pull request's news for its chat.
struct Notice {
    chat_id: String,
    text: String,
    url: String,
    number: i64,
}

async fn poll(store: &RuntimeStore, runtime: &AgentChatRuntime) {
    let rows = match store.list_watched_agent_chat_pull_requests().await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!("could not load chat pull request watches: {error}");
            return;
        }
    };
    let mut notices: Vec<Notice> = Vec::new();
    for row in rows {
        match poll_one(store, runtime, &row).await {
            Ok(Some(notice)) => notices.push(notice),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(chat_id = %row.chat_id, "chat pull request watch failed: {error}");
            }
        }
    }
    // A pass that changes several watched pull requests wakes their chat once.
    let mut chats: Vec<(String, Vec<Notice>)> = Vec::new();
    for notice in notices {
        match chats
            .iter_mut()
            .find(|(chat_id, _)| *chat_id == notice.chat_id)
        {
            Some((_, group)) => group.push(notice),
            None => chats.push((notice.chat_id.clone(), vec![notice])),
        }
    }
    for (chat_id, group) in chats {
        if let Err(error) = deliver(runtime, &chat_id, &group).await {
            tracing::warn!(chat_id = %chat_id, "chat pull request watch notice failed: {error}");
        }
    }
}

/// The host's setup instruction for a forge this computer cannot use.
fn unusable(snapshot: &Value) -> Option<String> {
    let kind = ForgeKind::from_wire(snapshot["provider"].as_str()?)?;
    let signed_out = match snapshot["authStatus"].as_str()? {
        "cliMissing" => false,
        "notAuthenticated" => true,
        _ => return None,
    };
    Some(super::pull_request_forges::provider_unavailable(kind, signed_out).wire_message())
}

/// The watched review, or why it could not be read as that pull request
/// (another repository's review of the same number reads as missing).
pub(crate) async fn read(
    store: &RuntimeStore,
    workspace_id: &str,
    row_number: i64,
    row_url: &str,
) -> Result<Value, ReadFailure> {
    let workspace = store
        .find_workspace(workspace_id)
        .await
        .ok()
        .flatten()
        .ok_or(ReadFailure::Missing)?;
    let mut snapshot =
        super::pull_request_forges::load_review_snapshot(store, &workspace, row_number)
            .await
            .map_err(|error| match &error {
                crate::terminal_host::host_error::HostError::Conflict { code, message, .. }
                    if code == "provider_unavailable" =>
                {
                    ReadFailure::Unusable(message.clone())
                }
                _ if error.wire_message().to_lowercase().contains("rate limit") => {
                    ReadFailure::RateLimited
                }
                _ => ReadFailure::Transient,
            })?;
    if let Some(reason) = unusable(&snapshot) {
        snapshot["unavailableReason"] = json!(reason);
    }
    if let Some(url) = snapshot["review"]["url"].as_str() {
        if parse_pull_request_url(url).ok().map(|parsed| parsed.url) != Some(row_url.to_owned()) {
            return Err(ReadFailure::Missing);
        }
    }
    Ok(snapshot)
}

async fn poll_one(
    store: &RuntimeStore,
    runtime: &AgentChatRuntime,
    row: &AgentChatPullRequest,
) -> anyhow::Result<Option<Notice>> {
    let chat = runtime
        .snapshot(&row.chat_id)
        .await
        .map_err(|error| anyhow::anyhow!(error.wire_message()))?;
    if chat["archived"] == true {
        return Ok(None);
    }
    let workspace_id = chat["workspaceId"].as_str().unwrap_or_default().to_owned();
    let snapshot = read(store, &workspace_id, row.number, &row.url).await;
    let state = row.watch_state.clone().unwrap_or_else(|| json!({}));
    let next = step(
        row.number,
        &row.url,
        &state,
        snapshot.as_ref().map_err(Clone::clone),
        chrono::Utc::now().timestamp_millis(),
    );
    // An unwatch while the read ran wins over this step.
    let current = store
        .agent_chat_pull_request(&row.chat_id, &row.url)
        .await?;
    if !current.is_some_and(|current| current.watching) {
        return Ok(None);
    }
    store
        .set_agent_chat_pull_request_watch(&row.chat_id, &row.url, !next.stop, Some(&next.state))
        .await?;
    Ok(next.notice.map(|text| Notice {
        chat_id: row.chat_id.clone(),
        text,
        url: row.url.clone(),
        number: row.number,
    }))
}

async fn deliver(
    runtime: &AgentChatRuntime,
    chat_id: &str,
    group: &[Notice],
) -> anyhow::Result<()> {
    let texts: Vec<String> = group.iter().map(|notice| notice.text.clone()).collect();
    let mut origin = json!({
        "kind": "pullRequestWatch",
        "url": group[0].url,
        "number": group[0].number,
    });
    if group.len() > 1 {
        origin["pullRequests"] = group
            .iter()
            .map(|notice| json!({"url": notice.url, "number": notice.number}))
            .collect();
    }
    runtime
        .send(
            chat_id,
            SendInput {
                client_message_id: format!("pull-request-watch:{}", uuid::Uuid::new_v4()),
                text: combine_notices(&texts),
                attachments: Vec::new(),
                delivery: "queue".into(),
                model: None,
                reasoning_effort: None,
                interaction_mode: None,
                runtime_mode_ceiling: None,
                origin: Some(origin),
            },
            CallerCtx::runtime(),
        )
        .await
        .map_err(|error| anyhow::anyhow!(error.wire_message()))?;
    Ok(())
}
