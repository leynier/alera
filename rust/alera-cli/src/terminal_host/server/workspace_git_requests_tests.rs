use super::*;

fn workspace(path: &str) -> Workspace {
    let now = chrono::Utc::now();
    Workspace {
        id: "ws-1".into(),
        instance_id: "instance".into(),
        host_id: alera_core::runtime::LOCAL_HOST_ID.into(),
        project_id: "project-1".into(),
        name: "feature".into(),
        branch: Some("feature".into()),
        path: path.to_string(),
        created_at: now,
        updated_at: now,
        kind: alera_core::runtime::WorkspaceKind::Linked,
        status: alera_core::runtime::WorkspaceStatus::Active,
        source_branch: None,
        reuses_existing_branch: false,
        is_pinned: false,
        is_archived: false,
        tag_ids: Vec::new(),
        tag_names: Vec::new(),
        parent_workspace_id: None,
        section_id: None,
        child_count: 0,
    }
}

#[test]
fn git_path_defaults_to_the_workspace_root() {
    let path = git_path(&workspace("/srv/repo/.worktrees/feature"), &json!({})).unwrap();
    assert_eq!(path, "/srv/repo/.worktrees/feature");
}

#[test]
fn git_path_accepts_a_source_control_root_inside_the_workspace() {
    let path = git_path(
        &workspace("/srv/repo/.worktrees/feature"),
        &json!({ "path": "/srv/repo/.worktrees/feature/packages/app" }),
    )
    .unwrap();
    assert_eq!(path, "/srv/repo/.worktrees/feature/packages/app");
}

#[test]
fn git_path_refuses_a_sibling_that_shares_the_prefix_text() {
    let error = git_path(
        &workspace("/srv/repo/.worktrees/feature"),
        &json!({ "path": "/srv/repo/.worktrees/feature-two" }),
    )
    .unwrap_err();
    assert!(error.to_string().contains("outside workspace"));
}

#[test]
fn git_path_refuses_a_parent_step_that_leaves_the_workspace() {
    for outside in [
        "/workspace/../outside",
        "/workspace/foo/../../outside",
        "/workspace/./../outside",
    ] {
        let error = git_path(&workspace("/workspace"), &json!({ "path": outside })).unwrap_err();
        assert!(
            error.to_string().contains("outside workspace"),
            "{outside}: {error}"
        );
    }
    // In-tree steps are refused too: the string reaches the OS unresolved,
    // and a caller only ever sends back paths it read from the host.
    assert!(!path_is_within("/workspace", "/workspace/foo/../bar"));
    assert!(!path_is_within(r"C:\repo", r"C:\repo\..\other"));
    assert!(path_is_within("/workspace", "/workspace/./src"));
}

#[test]
fn git_path_compares_windows_paths_without_case_or_separator_sensitivity() {
    let path = git_path(
        &workspace("C:\\Users\\dev\\repo"),
        &json!({ "path": "c:/users/dev/repo/src" }),
    )
    .unwrap();
    assert_eq!(path, "c:/users/dev/repo/src");
}

#[test]
fn git_errors_are_typed_conflicts_with_their_kind() {
    let error = git_conflict(GitError::new(
        alera_core::git::GitErrorKind::NotARepository,
        "/tmp/nowhere",
    ));
    let response = error.wire_response(7);
    assert_eq!(response["errorCode"], GIT_ERROR_CODE);
    assert_eq!(response["errorDetails"]["kind"], "notARepository");
    assert_eq!(response["error"], "/tmp/nowhere");
}

#[test]
fn status_of_a_fresh_repository_serializes_the_core_shape() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    {
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Alera Test").unwrap();
        config.set_str("user.email", "alera@example.com").unwrap();
    }
    std::fs::write(dir.path().join("readme.md"), "hello\n").unwrap();
    let path = dir.path().to_string_lossy().into_owned();

    let status = run_git_verb("git.status", path.clone(), &json!({})).unwrap();
    assert_eq!(status["entries"][0]["path"], "readme.md");
    assert_eq!(status["entries"][0]["area"], "untracked");
    assert_eq!(status["entries"][0]["status"], "untracked");

    run_git_verb(
        "git.stage",
        path.clone(),
        &json!({ "filePath": "readme.md" }),
    )
    .unwrap();
    let commit = run_git_verb("git.commit", path.clone(), &json!({ "message": "init" })).unwrap();
    assert_eq!(commit["oid"].as_str().unwrap().len(), 40);

    let state = run_git_verb("git.repositoryState", path.clone(), &json!({})).unwrap();
    assert_eq!(state["headMessage"], "init");
    assert_eq!(state["hasConflicts"], false);

    let history = run_git_verb("git.history", path.clone(), &json!({ "limit": 10 })).unwrap();
    assert_eq!(history["items"][0]["subject"], "init");
    assert_eq!(history["limit"], 10);

    let branches = run_git_verb("git.listBranches", path.clone(), &json!({})).unwrap();
    assert!(!branches.as_array().unwrap().is_empty());

    let explorer = run_git_verb("git.explorerStatus", path, &json!({})).unwrap();
    assert_eq!(explorer["entries"].as_array().unwrap().len(), 0);
}

#[test]
fn a_missing_repository_is_reported_with_the_not_a_repository_kind() {
    let dir = tempfile::tempdir().unwrap();
    let error = run_git_verb(
        "git.status",
        dir.path().to_string_lossy().into_owned(),
        &json!({}),
    )
    .unwrap_err();
    assert_eq!(
        error.wire_response(1)["errorDetails"]["kind"],
        "notARepository"
    );
}

#[test]
fn hosted_review_verbs_reach_the_core_and_answer_the_desktop_shape() {
    let dir = tempfile::tempdir().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    {
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Alera Test").unwrap();
        config.set_str("user.email", "alera@example.com").unwrap();
    }
    std::fs::write(dir.path().join("readme.md"), "hello\n").unwrap();
    let path = dir.path().to_string_lossy().into_owned();
    run_git_verb(
        "git.stage",
        path.clone(),
        &json!({ "filePath": "readme.md" }),
    )
    .unwrap();
    let commit = run_git_verb("git.commit", path.clone(), &json!({ "message": "init" })).unwrap();
    let head = commit["oid"].as_str().unwrap().to_string();
    let branch = run_git_verb("git.currentBranch", path.clone(), &json!({})).unwrap();
    // The repository serves as its own remote, which is all the fetch needs.
    repo.remote("origin", &path).unwrap();

    let range = run_git_verb(
        "git.fetchHostedReviewRange",
        path.clone(),
        &json!({ "remote": "origin", "baseBranch": branch, "headSha": head }),
    )
    .unwrap();
    assert_eq!(range["headOid"], head, "{range}");
    assert_eq!(range["baseOid"].as_str().unwrap().len(), 40, "{range}");
    let retention_id = range["retentionId"].as_str().unwrap().to_string();
    assert!(!retention_id.is_empty());

    run_git_verb(
        "git.persistHostedReviewRange",
        path.clone(),
        &json!({ "retentionId": retention_id }),
    )
    .unwrap();
    run_git_verb(
        "git.releaseHostedReviewRange",
        path.clone(),
        &json!({ "retentionId": retention_id }),
    )
    .unwrap();

    let missing_remote = run_git_verb(
        "git.fetchHostedReviewRange",
        path,
        &json!({ "remote": "nowhere", "baseBranch": "main", "headSha": head }),
    )
    .unwrap_err();
    assert_eq!(
        missing_remote.wire_response(1)["errorDetails"]["kind"],
        "remoteNotFound"
    );
}

#[test]
fn workspace_details_rpc_keeps_comparison_and_selected_commit_consistent() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_string_lossy().to_string();
    let repo = git2::Repository::init(&root).unwrap();
    repo.config().unwrap().set_str("user.name", "Test").unwrap();
    repo.config()
        .unwrap()
        .set_str("user.email", "test@example.com")
        .unwrap();
    std::fs::write(temp.path().join("a.txt"), "new\n").unwrap();
    let snapshot = run_git_verb("git.workspaceComparison", root.clone(), &json!({})).unwrap();
    assert_eq!(snapshot["added"], 1);
    let diff = run_git_verb(
        "git.workspaceComparisonDiff",
        root.clone(),
        &json!({"snapshot": snapshot, "filePath": "a.txt"}),
    )
    .unwrap();
    assert_eq!(diff["files"][0]["added"], snapshot["added"]);
    assert!(is_workspace_git_write("git.commitSelected"));
    let committed = run_git_verb(
        "git.commitSelected",
        root,
        &json!({"snapshot": snapshot, "filePaths": ["a.txt"], "message": "reviewed"}),
    )
    .unwrap();
    assert!(committed.as_str().is_some());
}

#[test]
fn stash_pop_takes_the_commit_of_the_stash_that_was_shown() {
    use super::super::mobile_source_control_snapshot::tests::{init_repo, run_git};
    let repo = tempfile::tempdir().unwrap();
    init_repo(repo.path());
    let path = repo.path().to_string_lossy().into_owned();
    let stash = |content: &str| {
        std::fs::write(repo.path().join("tracked.txt"), content).unwrap();
        run_git(repo.path(), &["stash", "push", "-q"]);
    };
    stash("two\n");
    let shown = run_git_verb("git.listStashes", path.clone(), &json!({})).unwrap();
    stash("three\n");

    // The stash moved to the second place, and is still the one that is meant.
    let payload = json!({ "stashIndex": 0, "stashOid": shown[0]["oid"] });
    run_git_verb("git.stashPop", path.clone(), &payload).unwrap();
    let content = || std::fs::read_to_string(repo.path().join("tracked.txt")).unwrap();
    assert_eq!(content(), "two\n");
    let error = run_git_verb("git.stashPop", path.clone(), &payload).unwrap_err();
    assert!(
        error.to_string().contains("not in the list any more"),
        "{error}"
    );
    run_git(repo.path(), &["checkout", "-q", "tracked.txt"]);

    // An older hub knows only the place.
    run_git_verb("git.stashPop", path, &json!({ "stashIndex": 0 })).unwrap();
    assert_eq!(content(), "three\n");
}
