use super::*;
use serde_json::json;

#[tokio::test]
async fn effort_validation_uses_exact_provider_instance_and_model_metadata() {
    let instance = ProviderInstanceConfig {
        provider_instance_id: uuid::Uuid::new_v4().to_string(),
        provider: "codex".into(),
        ..Default::default()
    };
    cache_effort_models(
        "codex",
        effort_cache_key("codex", Some(&instance)),
        vec![json!({"id":"exact-model","reasoningEfforts":["medium","high"]})],
    )
    .await;
    assert!(
        validate_effort("codex", Some(&instance), None, Some("exact-model"), "high")
            .await
            .is_ok()
    );
    assert!(
        validate_effort("codex", Some(&instance), None, Some("exact-model"), "xhigh")
            .await
            .is_err()
    );
    assert!(
        validate_effort("codex", Some(&instance), None, Some("custom-model"), "high")
            .await
            .is_err()
    );
    assert!(
        validate_effort("codex", Some(&instance), None, None, "high")
            .await
            .is_err()
    );
    assert!(
        validate_effort("pi", Some(&instance), None, Some("exact-model"), "high")
            .await
            .is_err()
    );
    assert!(cached_effort_models("cursor", Some(&instance))
        .await
        .is_none());
    assert!(cached_auth_evidence("codex", Some(&instance))
        .await
        .is_none());
}

#[tokio::test]
async fn antigravity_effort_validation_uses_the_probed_models() {
    let instance = ProviderInstanceConfig {
        provider_instance_id: uuid::Uuid::new_v4().to_string(),
        provider: "antigravity".into(),
        ..Default::default()
    };
    let probed = antigravity_models::probe_once(
        effort_cache_key("antigravity", Some(&instance)),
        std::time::Duration::from_secs(5),
        || async {
            Ok(vec![
                json!({"id":"gemini","providerDefault":true,"reasoningEfforts":["low","high"]}),
                json!({"id":"claude","providerDefault":false}),
            ])
        },
    )
    .await;
    antigravity_models::wait(probed).await.unwrap();
    let validate = |model: Option<&'static str>, effort: &'static str| {
        let instance = instance.clone();
        async move { validate_effort("antigravity", Some(&instance), None, model, effort).await }
    };
    assert!(validate(Some("gemini"), "high").await.is_ok());
    assert!(validate(None, "low").await.is_ok());
    assert!(validate(Some("gemini"), "max").await.is_err());
    assert!(validate(Some("claude"), "low").await.is_err());
}

#[tokio::test]
async fn cursor_auth_proof_preserves_check_time_and_expires_with_metadata() {
    let instance = ProviderInstanceConfig {
        provider_instance_id: uuid::Uuid::new_v4().to_string(),
        provider: "cursor".into(),
        ..Default::default()
    };
    let key = effort_cache_key("cursor", Some(&instance));
    cache_effort_models(
        "cursor",
        key.clone(),
        vec![json!({"id":"exact-cursor-model","reasoningEfforts":["low"]})],
    )
    .await;
    let (auth, timestamp) = cached_auth_evidence("cursor", Some(&instance))
        .await
        .unwrap();
    assert_eq!(auth, "signedIn");
    assert!(chrono::DateTime::parse_from_rfc3339(&timestamp).is_ok());
    assert!(validate_effort(
        "cursor",
        Some(&instance),
        None,
        Some("exact-cursor-model"),
        "low"
    )
    .await
    .is_ok());
    effort_cache().lock().await.get_mut(&key).unwrap().0 =
        std::time::Instant::now() - std::time::Duration::from_secs(121);
    assert!(cached_effort_models("cursor", Some(&instance))
        .await
        .is_none());
    assert!(cached_auth_evidence("cursor", Some(&instance))
        .await
        .is_none());
}

#[tokio::test]
async fn claude_effort_validation_uses_each_models_reported_levels() {
    let instance = ProviderInstanceConfig {
        provider_instance_id: uuid::Uuid::new_v4().to_string(),
        provider: "claudeAgent".into(),
        ..Default::default()
    };
    let key = effort_cache_key("claudeAgent", Some(&instance));
    cache_effort_models(
        "claudeAgent",
        key.clone(),
        vec![
            json!({"id":"claude-fable-5-2","reasoningEfforts":["low","high","xhigh","max"]}),
            json!({"id":"claude-haiku-5-5"}),
        ],
    )
    .await;
    let validate = |model: Option<&'static str>, effort: &'static str| {
        let instance = instance.clone();
        async move { validate_effort("claudeAgent", Some(&instance), None, model, effort).await }
    };
    assert!(validate(Some("claude-fable-5-2"), "xhigh").await.is_ok());
    assert!(validate(Some("claude-fable-5-2"), "medium").await.is_err());
    assert!(validate(Some("claude-haiku-5-5"), "low").await.is_err());
    // Claude Code's own default model reports no levels.
    assert!(validate(None, "high").await.is_err());
    // Discovery takes a CLI start, so the list outlives the two minutes others keep.
    effort_cache().lock().await.get_mut(&key).unwrap().0 =
        std::time::Instant::now() - std::time::Duration::from_secs(121);
    assert!(validate(Some("claude-fable-5-2"), "high").await.is_ok());
}
