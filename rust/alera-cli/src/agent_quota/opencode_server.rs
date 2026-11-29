// OpenCode 2 reports Go meters and Console spend limits itself, from the
// Console workspace it is signed in to, at `/api/experimental/usage/limits`,
// as T3 Code 63d5c6dfe4 reads it. An older server lacks the route, and a
// server signed in to no workspace reports no data; both keep the API-key
// readers.

const OPENCODE_SERVER_STARTUP: Duration = Duration::from_secs(10);
const OPENCODE_SERVER_PROBE: Duration = Duration::from_secs(5);
const OPENCODE_SERVER_PROBE_FAILED: &str = "OpenCode could not read workspace usage.";

#[derive(Debug, PartialEq)]
enum OpenCodeServerLimits {
    /// No such route, or no Console workspace: the key readers decide.
    Unsupported,
    /// The server could not read the workspace, with its reason.
    Failed(String),
    /// A workspace with neither a Go subscription nor spend limits.
    Empty,
    Windows(Vec<QuotaWindow>),
}

/// The Go snapshot from a local OpenCode server, when it reports one.
async fn fetch_opencode_server_snapshot() -> Option<QuotaSnapshot> {
    let limits = read_opencode_server_limits().await;
    let display_name = "OpenCode Go";
    match limits {
        OpenCodeServerLimits::Unsupported => None,
        OpenCodeServerLimits::Failed(message) => Some(QuotaSnapshot::unavailable(
            "opencode",
            "go",
            display_name,
            message,
        )),
        OpenCodeServerLimits::Empty => Some(QuotaSnapshot::unavailable(
            "opencode",
            "go",
            display_name,
            "The OpenCode Console workspace reports no Go subscription or spend limits",
        )),
        OpenCodeServerLimits::Windows(windows) => Some(QuotaSnapshot::ok(
            "opencode",
            "go",
            display_name,
            windows,
            Vec::new(),
        )),
    }
}

async fn read_opencode_server_limits() -> OpenCodeServerLimits {
    let config = opencode_agent_sdk::OpenCodeServerConfig {
        port: 0,
        cwd: home_dir(),
        startup_timeout: OPENCODE_SERVER_STARTUP,
        shutdown_timeout: Duration::from_secs(2),
        ..Default::default()
    };
    let Ok(mut server) = opencode_agent_sdk::OpenCodeServer::spawn(config).await else {
        return OpenCodeServerLimits::Unsupported;
    };
    let base = server.url().trim_end_matches('/').to_owned();
    let password = server.password().map(str::to_owned);
    let limits = tokio::time::timeout(
        OPENCODE_SERVER_PROBE,
        probe_opencode_server(&base, password.as_deref()),
    )
    .await
    .unwrap_or_else(|_| OpenCodeServerLimits::Failed(OPENCODE_SERVER_PROBE_FAILED.into()));
    let _ = server.close().await;
    limits
}

async fn probe_opencode_server(base: &str, password: Option<&str>) -> OpenCodeServerLimits {
    let client = reqwest::Client::new();
    let get = |path: &str| {
        let mut request = client
            .get(format!("{base}{path}"))
            .header(ACCEPT, "application/json");
        if let Some(password) = password {
            request = request.basic_auth("opencode", Some(password));
        }
        request.send()
    };
    let Ok(response) = get("/api/experimental/usage/limits").await else {
        return OpenCodeServerLimits::Failed(OPENCODE_SERVER_PROBE_FAILED.into());
    };
    let status = response.status().as_u16();
    let html = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.split(';').next().map(str::trim) == Some("text/html"));
    let body = response.json::<Value>().await.ok();
    opencode_server_limits(status, html, body.as_ref())
}

fn opencode_server_limits(
    status: u16,
    html: bool,
    body: Option<&Value>,
) -> OpenCodeServerLimits {
    if status == 404 || status == 405 || (status == 200 && html) {
        return OpenCodeServerLimits::Unsupported;
    }
    if !(200..300).contains(&status) {
        // OpenCode names the cause, such as an expired Console login.
        let message = body
            .and_then(|body| body.get("message"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|message| !message.is_empty())
            .unwrap_or(OPENCODE_SERVER_PROBE_FAILED);
        return OpenCodeServerLimits::Failed(message.to_owned());
    }
    let Some(body) = body else {
        return OpenCodeServerLimits::Failed(OPENCODE_SERVER_PROBE_FAILED.into());
    };
    let data = match body.get("data") {
        Some(Value::Null) | None => return OpenCodeServerLimits::Unsupported,
        Some(data) => data,
    };
    let mut windows = Vec::new();
    if let Some(go) = data.get("go").filter(|go| go.is_object()) {
        for (key, label, minutes) in [
            ("rolling", "Session", Some(SESSION_WINDOW_MINUTES)),
            ("weekly", "Weekly", Some(WEEKLY_WINDOW_MINUTES)),
            ("monthly", "Monthly", None),
        ] {
            let Some(meter) = go.get(key) else {
                return OpenCodeServerLimits::Failed(OPENCODE_SERVER_PROBE_FAILED.into());
            };
            let limited = meter.get("limited").and_then(Value::as_bool) == Some(true);
            let percent = meter.get("percent").and_then(numeric).unwrap_or(0.0);
            windows.push(QuotaWindow {
                label: format!("Go · {label}"),
                used_percent: if limited {
                    100.0
                } else {
                    percent.clamp(0.0, 100.0)
                },
                window_minutes: minutes,
                resets_at: meter
                    .get("resetsAt")
                    .and_then(Value::as_i64)
                    .map(normalize_timestamp_millis),
                reset_description: Some("OpenCode Console usage".to_string()),
            });
        }
    }
    let budgets = data
        .get("budgets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for budget in &budgets {
        windows.extend(budget_windows(budget));
    }
    if windows.is_empty() {
        OpenCodeServerLimits::Empty
    } else {
        OpenCodeServerLimits::Windows(windows)
    }
}

fn budget_windows(budget: &Value) -> Vec<QuotaWindow> {
    let text = |key: &str| budget.get(key).and_then(Value::as_str).unwrap_or_default();
    let (Some(limit), Some(spent)) = (
        budget.get("limit").and_then(numeric),
        budget.get("spent").and_then(numeric),
    ) else {
        return Vec::new();
    };
    let percent = |spent: f64| {
        if limit <= 0.0 {
            100.0
        } else {
            (spent / limit * 100.0).clamp(0.0, 100.0)
        }
    };
    let shared = budget.get("shared").and_then(Value::as_bool) == Some(true)
        || text("scope") == "combined";
    let scope = if shared { "Shared" } else { "Individual" };
    let models = budget
        .get("models")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let resets_at = budget
        .get("resetsAt")
        .and_then(Value::as_i64)
        .map(normalize_timestamp_millis);
    let window = |label: String, used_percent: f64| QuotaWindow {
        label,
        used_percent,
        window_minutes: None,
        resets_at,
        reset_description: Some("OpenCode Console spend limit".to_string()),
    };
    let model_name = |model: &Value| {
        model
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let per_model = text("per") == "model";
    if per_model
        && text("coverage") == "models"
        && !models.is_empty()
        && models.iter().all(|model| model.get("spent").is_some())
    {
        return models
            .iter()
            .map(|model| {
                let spent = model.get("spent").and_then(numeric).unwrap_or(spent);
                window(
                    format!("Console · {scope} · {}", model_name(model)),
                    percent(spent),
                )
            })
            .collect();
    }
    let covered = if text("coverage") == "all" {
        "All spend".to_owned()
    } else {
        let names = models.iter().map(model_name).collect::<Vec<_>>().join(", ");
        if names.is_empty() {
            "Models".to_owned()
        } else {
            names
        }
    };
    let suffix = if per_model { " · Most used model" } else { "" };
    vec![window(
        format!("Console · {scope} · {covered}{suffix}"),
        percent(spent),
    )]
}
