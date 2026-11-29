//! The delivery loop and the internal pump the edge cron can call when Cloud Run
//! throttles CPU between requests.

use std::time::Duration;

use axum::{extract::State, http::HeaderMap, Json};
use chrono::{DateTime, Utc};
use tokio::time::Instant;

use crate::{error::ApiError, state::AppState};

use super::delivery::{run_pass, PassSummary};

/// Wait after a pass that found work, and the shortest wait between passes.
const IDLE_POLL: Duration = Duration::from_secs(2);
/// Longest wait between empty passes. Ingest, new webhooks, and new MCP Events
/// subscriptions wake the loop at once, so this only bounds how long an orphaned
/// lease or an unwoken event waits, and lets the database go idle between events.
const MAX_IDLE_POLL: Duration = Duration::from_secs(5 * 60);
const PUMP_BUDGET: Duration = Duration::from_secs(20);

/// Runs passes until one finds nothing to do, bounded by `budget`.
pub async fn drain(state: &AppState, budget: Duration) -> Result<PassSummary, ApiError> {
    let deadline = Instant::now() + budget;
    let mut total = PassSummary::default();
    loop {
        let pass = run_pass(state).await?;
        total.fanned_out += pass.fanned_out;
        total.claimed += pass.claimed;
        total.delivered += pass.delivered;
        if pass.claimed == 0 && pass.fanned_out == 0 || Instant::now() >= deadline {
            return Ok(total);
        }
    }
}

/// The idle wait after a pass: back to the shortest wait once there was work or a
/// wake-up, otherwise twice the previous wait, at most `MAX_IDLE_POLL`.
fn next_idle_wait(previous: Duration, active: bool) -> Duration {
    if active {
        IDLE_POLL
    } else {
        (previous * 2).clamp(IDLE_POLL, MAX_IDLE_POLL)
    }
}

/// The sleep before the next pass: the idle wait, cut short so a scheduled retry or an
/// expiring lease is picked up on time, but never below `IDLE_POLL`.
fn sleep_before_next_pass(
    idle: Duration,
    next_due: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Duration {
    let Some(due) = next_due else { return idle };
    let until_due = (due - now).to_std().unwrap_or(Duration::ZERO);
    until_due.clamp(IDLE_POLL, idle.max(IDLE_POLL))
}

/// When the next queued delivery becomes claimable. Deliveries are not claimed without
/// signing secrets, and MCP Events deliveries are not claimed while that switch is off,
/// so neither shortens the wait.
async fn next_due(state: &AppState) -> Result<Option<DateTime<Utc>>, ApiError> {
    if state.events.secrets.is_none() {
        return Ok(None);
    }
    Ok(sqlx::query_scalar::<_, Option<DateTime<Utc>>>(
        r#"
        SELECT MIN(d.next_attempt_at) FROM event_deliveries d
        WHERE d.status IN ('pending', 'sending')
          AND ($1 OR NOT EXISTS (
              SELECT 1 FROM event_subscriptions s
              WHERE s.id = d.subscription_id AND s.target_kind = 'mcp_events'
          ))
        "#,
    )
    .bind(state.config.events.mcp_events_enabled)
    .fetch_one(&state.pool)
    .await?)
}

pub fn spawn(state: AppState) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut idle = IDLE_POLL;
        let mut woken = true;
        loop {
            let found_work = match drain(&state, Duration::from_secs(60)).await {
                Ok(pass) => pass.claimed > 0 || pass.fanned_out > 0,
                Err(error) => {
                    tracing::warn!(error = %error, "event delivery pass failed");
                    false
                }
            };
            idle = next_idle_wait(idle, found_work || woken);
            let sleep = if idle > IDLE_POLL {
                match next_due(&state).await {
                    Ok(due) => sleep_before_next_pass(idle, due, Utc::now()),
                    Err(error) => {
                        tracing::warn!(error = %error, "event delivery schedule check failed");
                        idle
                    }
                }
            } else {
                idle
            };
            woken = tokio::select! {
                _ = state.events.wake.notified() => true,
                _ = tokio::time::sleep(sleep) => false,
            };
        }
    })
}

/// `POST /v1/internal/event-deliveries/pump`: one bounded drain. The edge never
/// forwards this path from the internet; its cron calls the origin directly with the
/// origin token, which this handler requires even when direct origin access is allowed.
pub async fn pump(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<PassSummary>, ApiError> {
    crate::api::require_origin_token(&headers, &state)?;
    Ok(Json(drain(&state, PUMP_BUDGET).await?))
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
