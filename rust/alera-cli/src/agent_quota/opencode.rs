use crate::opencode_auth::{
    opencode_auth_key, opencode_data_dirs, opencode_go_api_keys, OPENCODE_GO_PROVIDER,
    OPENCODE_ZEN_PROVIDER,
};

#[cfg(test)]
use crate::opencode_auth::{opencode_data_dir_candidates, parse_opencode_auth_key};

const OPENCODE_GO_USAGE_URL: &str = "https://opencode.ai/zen/go/v1/usage";
const OPENCODE_GO_LIMITS: [(i64, &str); 3] = [
    (5 * 60, "5 Hour"),
    (7 * 24 * 60, "Weekly"),
    (30 * 24 * 60, "Monthly"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuotaAmount {
    label: String,
    currency: String,
    spent_amount: Option<f64>,
    remaining_amount: Option<f64>,
    limit_amount: Option<f64>,
    resets_at: Option<i64>,
    reset_description: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct OpenCodeUsageEntry {
    provider: String,
    cost: f64,
    created_at: i64,
}

async fn fetch_opencode_snapshot(account: &str) -> QuotaSnapshot {
    let display_name = if account == "go" {
        "OpenCode Go"
    } else {
        "OpenCode Zen"
    };
    let provider = if account == "go" {
        OPENCODE_GO_PROVIDER
    } else {
        OPENCODE_ZEN_PROVIDER
    };

    if account == "go" {
        return fetch_opencode_go_snapshot(display_name).await;
    }

    let Some(_api_key) = opencode_auth_key(provider).await else {
        return QuotaSnapshot::unavailable(
            "opencode",
            account,
            display_name,
            "OpenCode Zen API key was not found",
        );
    };
    let Some(database) = opencode_database_path().await else {
        return QuotaSnapshot::unavailable(
            "opencode",
            account,
            display_name,
            "OpenCode local database was not found",
        );
    };
    let entries = match read_opencode_usage(&database).await {
        Ok(entries) => entries,
        Err(error) => {
            return QuotaSnapshot::error(
                "opencode",
                account,
                display_name,
                format!("Unable to read OpenCode usage: {error}"),
            );
        }
    };
    let now = now_millis();
    let month_start = now - 30 * 24 * 60 * 60 * 1000;
    let spent = entries
        .into_iter()
        .filter(|entry| entry.provider == provider && entry.created_at >= month_start)
        .map(|entry| entry.cost)
        .sum::<f64>();
    QuotaSnapshot::estimated(
        "opencode",
        account,
        display_name,
        Vec::new(),
        vec![QuotaAmount {
            label: "Local Spend (30d)".to_string(),
            currency: "USD".to_string(),
            spent_amount: Some(spent.max(0.0)),
            remaining_amount: None,
            limit_amount: None,
            resets_at: None,
            reset_description: Some("Host-local estimate; Zen balance is unavailable".to_string()),
        }],
    )
}

async fn fetch_opencode_go_snapshot(display_name: &str) -> QuotaSnapshot {
    if let Some(snapshot) = fetch_opencode_server_snapshot().await {
        return snapshot;
    }
    let database = opencode_database_path().await;
    let keys = opencode_go_api_keys(database.as_deref()).await;
    let client = reqwest::Client::new();
    let response = send_with_key_fallback(
        &keys,
        |api_key| {
            client
                .get(OPENCODE_GO_USAGE_URL)
                .header(AUTHORIZATION, format!("Bearer {api_key}"))
                .header(ACCEPT, "application/json")
                .timeout(FETCH_TIMEOUT)
                .send()
        },
        |response| {
            response.as_ref().is_ok_and(|response| {
                matches!(
                    response.status(),
                    reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN
                )
            })
        },
    )
    .await;
    let response = match response {
        None => {
            return QuotaSnapshot::unavailable(
                "opencode",
                "go",
                display_name,
                "OpenCode Go API key was not found",
            );
        }
        Some(Ok(response)) => response,
        Some(Err(error)) => {
            return QuotaSnapshot::error(
                "opencode",
                "go",
                display_name,
                format!("OpenCode Go usage request failed: {error}"),
            );
        }
    };
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return QuotaSnapshot::unavailable(
            "opencode",
            "go",
            display_name,
            "OpenCode Go API key was rejected",
        );
    }
    if status == reqwest::StatusCode::FORBIDDEN {
        return QuotaSnapshot::unavailable(
            "opencode",
            "go",
            display_name,
            "OpenCode Go subscription is not active",
        );
    }
    if !status.is_success() {
        return QuotaSnapshot::error(
            "opencode",
            "go",
            display_name,
            format!("OpenCode Go usage request failed (HTTP {status})"),
        );
    }
    let data: Value = match response.json().await {
        Ok(value) => value,
        Err(error) => {
            return QuotaSnapshot::error(
                "opencode",
                "go",
                display_name,
                format!("Unable to parse OpenCode Go usage: {error}"),
            );
        }
    };
    match parse_opencode_go_usage(&data) {
        Some(windows) => QuotaSnapshot::ok("opencode", "go", display_name, windows, Vec::new()),
        None => QuotaSnapshot::error(
            "opencode",
            "go",
            display_name,
            "OpenCode Go usage response did not include usage windows",
        ),
    }
}

/// Sends with each key in order while the previous one was rejected; `None`
/// without keys.
async fn send_with_key_fallback<T, F, Fut>(
    keys: &[String],
    mut send: F,
    rejected: impl Fn(&T) -> bool,
) -> Option<T>
where
    F: FnMut(&str) -> Fut,
    Fut: std::future::Future<Output = T>,
{
    let (first, rest) = keys.split_first()?;
    let mut response = send(first).await;
    for key in rest {
        if !rejected(&response) {
            break;
        }
        response = send(key).await;
    }
    Some(response)
}

async fn opencode_database_path() -> Option<PathBuf> {
    let data_dirs = opencode_data_dirs().await;
    if let Some(value) = shell_environment_value("OPENCODE_DB").await {
        let path = PathBuf::from(value.trim());
        if path.is_absolute() {
            return Some(path);
        }
        if !path.as_os_str().is_empty() {
            return data_dirs.first().map(|data_dir| data_dir.join(path));
        }
    }
    data_dirs
        .iter()
        .map(|data_dir| data_dir.join("opencode.db"))
        .find(|path| path.exists())
        .or_else(|| {
            data_dirs
                .first()
                .map(|data_dir| data_dir.join("opencode.db"))
        })
}

async fn read_opencode_usage(path: &PathBuf) -> Result<Vec<OpenCodeUsageEntry>> {
    if !path.exists() {
        anyhow::bail!("database does not exist");
    }
    let options = sqlx::sqlite::SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .create_if_missing(false)
        .busy_timeout(std::time::Duration::from_secs(2));
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .context("opening OpenCode database")?;
    let result = read_message_usage(&pool).await?;
    if !result.is_empty() {
        pool.close().await;
        return Ok(result);
    }
    let result = read_session_message_usage(&pool).await?;
    if !result.is_empty() {
        pool.close().await;
        return Ok(result);
    }
    let result = read_session_usage(&pool).await?;
    pool.close().await;
    Ok(result)
}

async fn read_message_usage(pool: &sqlx::SqlitePool) -> Result<Vec<OpenCodeUsageEntry>> {
    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'message'",
    )
    .fetch_one(pool)
    .await?;
    if exists == 0 {
        return Ok(Vec::new());
    }
    let rows = sqlx::query("SELECT time_created, data FROM message")
        .fetch_all(pool)
        .await?;
    let mut entries = Vec::new();
    for row in rows {
        let created_at: i64 = row.try_get("time_created")?;
        let data: String = row.try_get("data")?;
        if let Some(entry) = parse_opencode_usage_entry(created_at, &data) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

async fn read_session_message_usage(pool: &sqlx::SqlitePool) -> Result<Vec<OpenCodeUsageEntry>> {
    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'session_message'",
    )
    .fetch_one(pool)
    .await?;
    if exists == 0 {
        return Ok(Vec::new());
    }
    let rows = sqlx::query("SELECT time_created, data FROM session_message")
        .fetch_all(pool)
        .await?;
    let mut entries = Vec::new();
    for row in rows {
        let created_at: i64 = row.try_get("time_created")?;
        let data: String = row.try_get("data")?;
        if let Some(entry) = parse_session_message_usage_entry(created_at, &data) {
            entries.push(entry);
        }
    }
    Ok(entries)
}

async fn read_session_usage(pool: &sqlx::SqlitePool) -> Result<Vec<OpenCodeUsageEntry>> {
    let exists = sqlx::query_scalar::<_, i64>(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'session'",
    )
    .fetch_one(pool)
    .await?;
    if exists == 0 {
        return Ok(Vec::new());
    }
    let rows = sqlx::query("SELECT time_created, cost, model FROM session")
        .fetch_all(pool)
        .await?;
    let mut entries = Vec::new();
    for row in rows {
        let created_at: i64 = row.try_get("time_created")?;
        let cost: f64 = row.try_get("cost")?;
        let model: Option<String> = row.try_get("model")?;
        let Some(model) = model.and_then(|value| serde_json::from_str::<Value>(&value).ok()) else {
            continue;
        };
        let Some(provider) = model
            .get("providerID")
            .or_else(|| model.get("providerId"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        if cost.is_finite() && cost >= 0.0 {
            entries.push(OpenCodeUsageEntry {
                provider: provider.to_string(),
                cost,
                created_at,
            });
        }
    }
    Ok(entries)
}

fn parse_opencode_usage_entry(created_at: i64, raw: &str) -> Option<OpenCodeUsageEntry> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let info = value.get("info").unwrap_or(&value);
    if info.get("role").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let provider = info
        .get("providerID")
        .or_else(|| info.get("providerId"))
        .and_then(Value::as_str)?
        .trim();
    let cost = info.get("cost").and_then(numeric)?;
    (provider == OPENCODE_GO_PROVIDER || provider == OPENCODE_ZEN_PROVIDER).then_some(
        OpenCodeUsageEntry {
            provider: provider.to_string(),
            cost: cost.max(0.0),
            created_at,
        },
    )
}

fn parse_session_message_usage_entry(created_at: i64, raw: &str) -> Option<OpenCodeUsageEntry> {
    let value: Value = serde_json::from_str(raw).ok()?;
    if value.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    let model = value.get("model")?;
    let provider = model
        .get("providerID")
        .or_else(|| model.get("providerId"))
        .and_then(Value::as_str)?
        .trim();
    let cost = value.get("cost").and_then(numeric)?;
    (provider == OPENCODE_GO_PROVIDER || provider == OPENCODE_ZEN_PROVIDER).then_some(
        OpenCodeUsageEntry {
            provider: provider.to_string(),
            cost: cost.max(0.0),
            created_at,
        },
    )
}

fn parse_opencode_go_usage(data: &Value) -> Option<Vec<QuotaWindow>> {
    let usage = data.get("usage")?;
    let mut windows = Vec::new();
    for (key, (minutes, label)) in [
        ("rolling", OPENCODE_GO_LIMITS[0]),
        ("weekly", OPENCODE_GO_LIMITS[1]),
        ("monthly", OPENCODE_GO_LIMITS[2]),
    ] {
        let item = usage.get(key)?;
        let percent = numeric(item.get("percent")?)?;
        let resets_at = item
            .get("resetsAt")
            .and_then(Value::as_str)
            .and_then(parse_timestamp_millis);
        windows.push(QuotaWindow {
            label: label.to_string(),
            used_percent: percent.clamp(0.0, 100.0),
            window_minutes: Some(minutes),
            resets_at,
            reset_description: Some("OpenCode account usage".to_string()),
        });
    }
    Some(windows)
}

include!("opencode_server.rs");

#[cfg(test)]
mod opencode_tests {
    use super::*;

    include!("opencode_tests.rs");
}
