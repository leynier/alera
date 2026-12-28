//! A move that Git could not do without losing a file is refused before anything
//! is written down, and works after the person moved that file.

use super::*;
use crate::runtime::WorkspaceRelocationIntent;

fn stashes(path: &str) -> usize {
    let mut count = 0;
    Repository::open(path)
        .unwrap()
        .stash_foreach(|_, _, _| {
            count += 1;
            true
        })
        .unwrap();
    count
}

async fn assert_refused(store: &RuntimeStore, intent: &WorkspaceRelocationIntent, place: &str) {
    let error = store
        .prepare_local_workspace_relocation(intent.clone())
        .await
        .unwrap_err();
    assert!(
        error.to_string().contains(&format!("\"{place}\"")),
        "{error:#}"
    );
    let journals: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM workspaceRelocations WHERE completed = 0")
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(journals, 0);
}

async fn relocate(store: &RuntimeStore, intent: WorkspaceRelocationIntent) -> Workspace {
    let journal = store
        .prepare_local_workspace_relocation(intent)
        .await
        .unwrap();
    store
        .resume_local_workspace_relocation(&journal.id, || Ok(()))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_move_is_refused_before_it_starts_and_possible_again_later() {
    let (directory, store, template) = fixture().await;
    let main = Path::new(&template.source.path);
    std::fs::write(main.join(".git/info/exclude"), "*.log\n").unwrap();
    std::fs::create_dir(main.join("new")).unwrap();
    std::fs::write(main.join("new/file.txt"), "new work").unwrap();
    std::fs::write(main.join("new/x.log"), "ignored work").unwrap();
    std::fs::write(main.join("tracked.txt"), "edited work").unwrap();
    let intent = WorkspaceRelocationIntent {
        workspace_id: template.source.id.clone(),
        to_project_checkout: false,
        destination_path: Some(template.destination.path.clone()),
        branch: Some("task".into()),
        replacement_branch: None,
        move_changes: true,
        shared_impact_confirmed: true,
    };
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap();
    Repository::init(main.join("new/repository")).unwrap();
    std::fs::write(main.join("new/repository/file.txt"), "other work").unwrap();
    let linked = relocate(&store, intent.clone()).await;
    let child = Path::new(&linked.path);
    assert_eq!(read(child.join("new/file.txt")), "new work");
    assert_eq!(read(child.join("tracked.txt")), "edited work");
    // What Git does not move stays in the source, beside the restored files.
    assert_eq!(read(main.join("new/x.log")), "ignored work");
    assert_eq!(read(main.join("new/repository/file.txt")), "other work");
    assert!(!main.join("new/file.txt").exists());
    assert_eq!(read(main.join("tracked.txt")), "original\n");
    std::fs::remove_dir_all(main.join("new")).unwrap();

    // Back to a project checkout that has an ignored file of the same name.
    std::fs::write(child.join("same.log"), "tracked from now on").unwrap();
    let repo = Repository::open(child).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("same.log")).unwrap();
    index.write().unwrap();
    std::fs::write(main.join("same.log"), "ignored work").unwrap();
    let back = WorkspaceRelocationIntent {
        workspace_id: linked.id.clone(),
        to_project_checkout: true,
        destination_path: None,
        branch: None,
        ..intent
    };
    let before = stashes(&template.source.path);
    assert_refused(&store, &back, "same.log").await;
    assert_eq!(read(main.join("same.log")), "ignored work");
    assert_eq!(read(child.join("same.log")), "tracked from now on");
    assert_eq!(stashes(&template.source.path), before);

    std::fs::remove_file(main.join("same.log")).unwrap();
    // The worktree goes away after the move, and nothing in it may.
    Repository::init(child.join("inner")).unwrap();
    std::fs::write(child.join("inner/file.txt"), "other work").unwrap();
    assert_refused(&store, &back, "inner").await;
    assert_eq!(read(child.join("inner/file.txt")), "other work");
    assert_eq!(stashes(&template.source.path), before);

    std::fs::rename(child.join("inner"), directory.path().join("inner")).unwrap();
    relocate(&store, back).await;
    assert_eq!(read(main.join("same.log")), "tracked from now on");
    assert_eq!(read(main.join("tracked.txt")), "edited work");
}
