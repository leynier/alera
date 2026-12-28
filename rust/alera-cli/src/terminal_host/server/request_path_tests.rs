//! An action request reaches only the file it names. Only a request without a
//! path means the whole workspace.

use std::collections::BTreeMap;
use std::fs;

use alera_core::runtime::RuntimeStore;
use serde_json::{json, Value};

use super::mobile_source_control_snapshot::tests::init_repo;
use super::mobile_source_control_write_requests::handle_mobile_git_request;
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
