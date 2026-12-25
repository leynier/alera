use super::tests::service_fixture;
use super::*;

#[tokio::test]
async fn satellite_reverse_call_cannot_claim_human_parent_authority_from_payload_fields() {
    let (_root, router, host, _runtime, service) = service_fixture().await;
    for verb in ["delegate", "send"] {
        let payload = json!({"requestId":verb, "parentChatId":"remote-chat", "actor":"desktop", "scope":"desktop",
            "task":"brief", "target":{"workspace":{"workspaceId":"task"}},
            "chatId":"remote-chat", "message":"brief", "expectReply":true});
        let error = answer_remote_orchestration(
            Some(service.clone()),
            router.clone(),
            "satellite",
            &format!("chatOrchestration.{verb}"),
            &payload,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.wire_response(0)["errorCode"], "chat_scope_denied");
    }
    assert!(!host
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(_, _, payload)| payload["operation"] == "create"));
}

#[tokio::test]
async fn remote_bound_agent_cannot_replace_its_parent_with_another_chat() {
    let (_root, router, _host, _runtime, service) = service_fixture().await;
    let authority =
        json!({"originChatId":"remote-chat", "generation":3, "credentialHash":"a".repeat(64)});
    let payload = json!({"requestId":"spoof-parent", "parentChatId":"unrelated-chat",
        "task":"brief", "target":{"workspace":{"workspaceId":"task"}}});
    let error = answer_remote_orchestration(
        Some(service),
        router,
        "satellite",
        "chatOrchestration.delegate",
        &payload,
        Some(&authority),
    )
    .await
    .unwrap_err();
    assert_eq!(error.wire_response(0)["errorCode"], "not_in_lineage");
}

#[tokio::test]
async fn human_parent_validation_uses_the_authoritative_remote_host_snapshot() {
    let (_root, _router, host, _runtime, service) = service_fixture().await;
    host.snapshot.lock().unwrap()["archived"] = json!(true);
    let caller = OrchestrationCaller::human(CallerCtx {
        scope: "mobile:phone".into(),
        actor: "mobile:phone".into(),
        mobile: true,
    });
    let payload = json!({"requestId":"archived", "parentChatId":"remote-chat", "task":"brief",
        "target":{"workspace":{"workspaceId":"task"}}});
    let error = service
        .handle("delegate", &payload, &caller)
        .await
        .unwrap_err();
    assert_eq!(error.wire_response(0)["errorCode"], "chat_archived");
    assert!(host
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(workspace, verb, payload)| workspace == "task"
            && verb == INTERNAL_CHAT_REQUEST
            && payload["op"] == json!("Snapshot")));
}

/// Whoever controls a server starts nothing outside it, with or without the
/// credential of a chat that runs there.
#[tokio::test]
async fn a_remote_host_starts_and_steers_agents_only_in_its_own_workspaces() {
    let (_root, router, host, _runtime, service) = service_fixture().await;
    let mut desktop = router.store.find_workspace("task").await.unwrap().unwrap();
    desktop.id = "desktop".into();
    desktop.instance_id = "desktop-instance".into();
    desktop.host_id = "local".into();
    router.store.upsert_workspace(desktop).await.unwrap();
    router
        .store
        .upsert_workspace_tab(
            crate::terminal_host::server::agent_chat_runtime::tab_directory::chat_tab_record(
                "desktop-tab",
                "desktop",
                "Desktop Chat",
                json!({"chatId":"desktop-chat", "provider":"codex", "providerInstanceId":"codex"}),
            ),
        )
        .await
        .unwrap();
    let authority =
        json!({"originChatId":"remote-chat", "generation":3, "credentialHash":"a".repeat(64)});
    let new_workspace = |host_id: &str| {
        json!({"task":"brief", "target":{"newWorkspace":{"projectId":"project", "hostId":host_id,
            "mode":"worktree", "branch":"work"}}})
    };
    let refused = [
        (
            "delegate",
            json!({"task":"brief", "target":{"workspace":{"workspaceId":"desktop"}}}),
        ),
        (
            "delegate",
            json!({"task":"brief", "target":{"chat":{"chatId":"desktop-chat"}}}),
        ),
        ("delegate", new_workspace("local")),
        ("delegate", new_workspace("another-host")),
        (
            "respond",
            json!({"chatId":"desktop-chat", "runtimeRequestId":"r",
            "response":{"decision":"accept"}}),
        ),
        (
            "configure",
            json!({"chatId":"desktop-chat", "runtimeMode":"full-access"}),
        ),
    ];
    for authority in [None, Some(&authority)] {
        for (verb, payload) in &refused {
            let error = ask(&service, &router, verb, payload, authority).await;
            assert_eq!(
                error.unwrap_err().wire_response(0)["errorCode"],
                "chat_scope_denied",
                "{verb} {payload}"
            );
        }
    }
    router
        .store
        .create_chat_orchestration_task(
            alera_core::runtime::NewChatOrchestrationTask {
                task_id: "desktop-task".into(),
                kind: alera_core::runtime::ChatOrchestrationTaskKind::Delegate,
                caller_scope: "desktop".into(),
                parent_task_id: None,
                parent_chat_id: None,
                child_chat_id: Some("desktop-chat".into()),
                project_id: None,
                workspace_id: Some("desktop".into()),
                host_id: Some("local".into()),
                target: alera_core::runtime::ChatOrchestrationTarget::Chat {
                    chat_id: "desktop-chat".into(),
                },
                title: None,
                role: None,
                brief: "work".into(),
                notify: alera_core::runtime::ChatOrchestrationNotify::Never,
                launch_options: None,
            },
            None,
        )
        .await
        .unwrap();
    for (verb, payload) in [
        (
            "send",
            json!({"chatId":"desktop-chat", "message":"run this"}),
        ),
        ("interrupt", json!({"chatId":"desktop-chat"})),
        ("cancel", json!({"taskId":"desktop-task"})),
    ] {
        let error = ask(&service, &router, verb, &payload, None).await;
        assert_eq!(
            error.unwrap_err().wire_response(0)["errorCode"],
            "chat_scope_denied",
            "{verb}"
        );
    }

    // Its own workspace is still its to use.
    let own = json!({"chatId":"remote-chat", "runtimeMode":"approval-required"});
    if let Err(error) = ask(&service, &router, "configure", &own, None).await {
        assert_ne!(error.wire_response(0)["errorCode"], "chat_scope_denied");
    }
    assert!(host
        .calls
        .lock()
        .unwrap()
        .iter()
        .any(|(_, _, payload)| payload["operation"] == "command"));
}

async fn ask(
    service: &ChatOrchestrationService,
    router: &RemoteChatRouter,
    verb: &str,
    payload: &Value,
    authority: Option<&Value>,
) -> HostResult<Value> {
    let mut payload = payload.clone();
    payload["requestId"] = json!(uuid::Uuid::new_v4().to_string());
    answer_remote_orchestration(
        Some(service.clone()),
        router.clone(),
        "satellite",
        &format!("chatOrchestration.{verb}"),
        &payload,
        authority,
    )
    .await
}
