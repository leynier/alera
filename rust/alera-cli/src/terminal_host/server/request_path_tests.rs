//! A request reaches only the file it names, with every space of its name. Only a
//! request without a path means the whole workspace.

use std::collections::BTreeMap;
use std::fs;

use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};

use super::mobile_explorer_requests::list_mobile_workspace_explorer;
use super::mobile_source_control_snapshot::tests::{init_repo, run_git};
use super::mobile_source_control_write_requests::handle_mobile_git_request;
use super::workspace_file_mutation_requests::handle_workspace_file_mutation;
use super::workspace_git_requests::handle_workspace_git_request;
use crate::terminal_host::host_error::HostResult;

struct Fixture {
    _directory: tempfile::TempDir,
    checkout: std::path::PathBuf,
    store: RuntimeStore,
    workspace_id: String,
}

impl Fixture {
    async fn new(files: &[&str]) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let checkout = directory.path().join("one/checkout");
        fs::create_dir_all(&checkout).unwrap();
        init_repo(&checkout);
        for file in files {
            fs::write(checkout.join(file), "new work").unwrap();
        }
        let store = RuntimeStore::open(&directory.path().join("runtime"))
            .await
            .unwrap();
        let workspace =
            crate::project_management::register_project(&store, checkout.to_str().unwrap(), None)
                .await
                .unwrap()
                .initial_workspace
                .unwrap();
        Self {
            _directory: directory,
            checkout,
            store,
            workspace_id: workspace.id,
        }
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fs::read_dir(&self.checkout)
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| entry.file_type().unwrap().is_file())
            .map(|entry| {
                let name = entry.file_name().into_string().unwrap();
                (name, fs::read(entry.path()).unwrap())
            })
            .collect()
    }

    fn payload(&self, mut payload: Value) -> Value {
        payload["workspaceId"] = json!(self.workspace_id);
        payload
    }

    fn exists(&self, name: &str) -> bool {
        self.checkout.join(name).exists()
    }

    fn staged(&self) -> Vec<String> {
        run_git(&self.checkout, &["ls-files", "--stage", "-z"])
            .split('\0')
            .filter_map(|line| line.split_once('\t'))
            .map(|(_, name)| name.to_string())
            .filter(|name| name.trim() == "a.txt")
            .collect()
    }

    /// Sends the discard of [path] in each form a client can use.
    async fn discard(&self, form: usize, path: Option<Value>) -> HostResult<Value> {
        let mut payload = json!({ "workspaceId": self.workspace_id });
        let (verb, key) = [
            ("git.discard", "filePath"),
            ("git.discardArea", "filePath"),
            ("mobile.git.discard", "path"),
            ("mobile.git.discard", "path"),
        ][form];
        if form % 2 == 1 {
            payload["area"] = json!("untracked");
        }
        if let Some(path) = path {
            payload[key] = path;
        }
        if form < 2 {
            handle_workspace_git_request(&self.store, verb, &payload).await
        } else {
            handle_mobile_git_request(&self.store, verb, &payload).await
        }
    }
}

#[tokio::test]
async fn a_path_that_names_no_file_is_refused() {
    let fixture = Fixture::new(&["a.txt", "b.txt"]).await;
    let before = fixture.files();
    for form in 0..4 {
        for path in [
            json!(""),
            json!("."),
            json!("/"),
            json!(5),
            json!(["a.txt"]),
        ] {
            let result = fixture.discard(form, Some(path.clone())).await;
            assert!(result.is_err(), "{form} {path}");
        }
        // A file can have this name, but none here has it.
        fixture.discard(form, Some(json!("  "))).await.unwrap();
        assert_eq!(fixture.files(), before, "{form}");
    }
}

#[tokio::test]
async fn a_path_is_used_as_it_was_sent() {
    for form in 0..4 {
        let fixture = Fixture::new(&[" a.txt", "a.txt"]).await;
        let mut expected = fixture.files();
        expected.remove(" a.txt");
        fixture.discard(form, Some(json!(" a.txt"))).await.unwrap();
        assert_eq!(fixture.files(), expected, "{form}");
    }
}

#[tokio::test]
async fn a_request_without_a_path_means_the_whole_workspace() {
    for form in 0..4 {
        for path in [None, Some(Value::Null)] {
            let fixture = Fixture::new(&["a.txt", "b.txt"]).await;
            fixture.discard(form, path).await.unwrap();
            let left = fixture.files();
            assert!(!left.contains_key("a.txt") && !left.contains_key("b.txt"));
        }
    }
}

#[tokio::test]
async fn git_actions_keep_the_spaces_of_a_name() {
    git_actions_reach_only(" a.txt").await;
    // Windows drops a space at the end of a file name.
    #[cfg(unix)]
    git_actions_reach_only("a.txt ").await;
}

async fn git_actions_reach_only(name: &str) {
    for (verb, mobile) in [
        (["git.stage", "git.unstage", "git.discard"], false),
        (
            ["git.stageArea", "git.unstageArea", "git.discardArea"],
            false,
        ),
        (
            [
                "mobile.git.stage",
                "mobile.git.unstage",
                "mobile.git.discard",
            ],
            true,
        ),
    ] {
        let fixture = Fixture::new(&[name, "a.txt"]).await;
        let key = if mobile { "path" } else { "filePath" };
        let areas = ["untracked", "staged", "untracked"];
        for (step, (verb, area)) in verb.into_iter().zip(areas).enumerate() {
            let payload = fixture.payload(json!({ key: name, "area": area }));
            if mobile {
                handle_mobile_git_request(&fixture.store, verb, &payload).await
            } else {
                handle_workspace_git_request(&fixture.store, verb, &payload).await
            }
            .unwrap();
            let expected = if step == 0 { vec![name] } else { Vec::new() };
            assert_eq!(fixture.staged(), expected, "{verb}");
        }
        assert!(!fixture.exists(name));
        assert!(fixture.exists("a.txt"));
    }
}

#[tokio::test]
async fn explorer_targets_keep_the_spaces_of_a_folder() {
    let fixture = Fixture::new(&["a.txt", "b.txt"]).await;
    for folder in [" dir", "dir"] {
        fs::create_dir(fixture.checkout.join(folder)).unwrap();
    }
    for (verb, payload) in [
        (
            "workspace.files.create",
            json!({"parentRelativePath": " dir", "name": "new.txt"}),
        ),
        (
            "workspace.files.copy",
            json!({"relativePath": "a.txt", "targetParentRelativePath": " dir"}),
        ),
        (
            "workspace.files.move",
            json!({"relativePath": "b.txt", "targetParentRelativePath": " dir"}),
        ),
    ] {
        handle_workspace_file_mutation(&fixture.store, verb, &fixture.payload(payload))
            .await
            .unwrap();
    }
    for name in ["new.txt", "a.txt", "b.txt"] {
        assert!(fixture.exists(&format!(" dir/{name}")), "{name}");
        assert!(!fixture.checkout.join("dir").join(name).exists());
    }

    let payload = fixture.payload(json!({"relativePath": " dir"}));
    let listing = list_mobile_workspace_explorer(&fixture.store, &payload)
        .await
        .unwrap();
    assert_eq!(listing["entries"].as_array().unwrap().len(), 3, "{listing}");
}

#[tokio::test]
async fn a_folder_of_only_spaces_is_not_the_workspace_root() {
    let fixture = Fixture::new(&[]).await;
    let payload = fixture.payload(json!({"parentRelativePath": "  ", "name": "new.txt"}));
    handle_workspace_file_mutation(&fixture.store, "workspace.files.create", &payload)
        .await
        .unwrap_err();
    assert!(!fixture.exists("new.txt"));
    for verb in ["workspace.files.delete", "workspace.files.rename"] {
        let payload = fixture.payload(json!({"relativePath": "  ", "newName": "x"}));
        handle_workspace_file_mutation(&fixture.store, verb, &payload)
            .await
            .unwrap_err();
    }
}
