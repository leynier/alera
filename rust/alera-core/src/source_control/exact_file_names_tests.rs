//! Stage, unstage and discard on names that have no exact text. Every case
//! compares the whole index and every file on disk, so a change to a file the
//! request did not mean fails.

use std::collections::BTreeMap;

use super::*;

type Snapshot = (BTreeMap<Vec<u8>, String>, BTreeMap<Vec<u8>, Vec<u8>>);

const GENUINE: &str = "bad\u{FFFD}.txt";
const ODD: &[u8] = b"bad\xff.txt";

struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        init_repository(root.path());
        let fixture = Self { root };
        fixture.write("normal.txt", "normal\n");
        fixture.commit();
        fixture
    }

    fn repo(&self) -> Repository {
        Repository::open(self.root.path()).unwrap()
    }

    fn workspace(&self) -> String {
        self.root.path().to_str().unwrap().to_string()
    }

    fn write(&self, name: impl AsRef<Path>, content: &str) {
        let path = self.root.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    fn stage_everything(&self) {
        let repo = self.repo();
        let mut index = repo.index().unwrap();
        index.update_all(["*"], None).unwrap();
        index
            .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
    }

    fn commit(&self) {
        self.stage_everything();
        commit_index(&self.repo());
    }

    /// Adds a name to the index without a file, which works on every platform.
    fn add_index_name(&self, name: &[u8], content: &str) {
        let repo = self.repo();
        let mut index = repo.index().unwrap();
        let zero = git2::IndexTime::new(0, 0);
        index
            .add(&git2::IndexEntry {
                ctime: zero,
                mtime: zero,
                dev: 0,
                ino: 0,
                mode: 0o100644,
                uid: 0,
                gid: 0,
                file_size: 0,
                id: repo.blob(content.as_bytes()).unwrap(),
                flags: 0,
                flags_extended: 0,
                path: name.to_vec(),
            })
            .unwrap();
        index.write().unwrap();
    }

    fn snapshot(&self) -> Snapshot {
        let index = self
            .repo()
            .index()
            .unwrap()
            .iter()
            .map(|entry| (entry.path, format!("{:o} {}", entry.mode, entry.id)))
            .collect();
        let mut disk = BTreeMap::new();
        read_files(self.root.path(), self.root.path(), &mut disk);
        (index, disk)
    }

    fn index_has(&self, name: &[u8]) -> bool {
        self.snapshot().0.contains_key(name)
    }

    fn on_disk(&self, name: &[u8]) -> Option<String> {
        let content = self.snapshot().1.remove(name)?;
        Some(String::from_utf8(content).unwrap())
    }

    /// Runs every single-file form of the three actions and expects each to
    /// refuse and to leave the index and the disk as they were.
    fn assert_all_refuse(&self, workspace: &str, text: &str) {
        let before = self.snapshot();
        for (action, result) in every_action(workspace, text) {
            let error = result.expect_err(action);
            assert_eq!(error.kind, GitErrorKind::Conflict, "{action}");
            assert!(error.context.contains(text), "{action}: {}", error.context);
            assert!(self.snapshot() == before, "{action} changed something");
        }
    }
}

type Action = (&'static str, Result<(), GitError>);

fn every_action(workspace: &str, text: &str) -> impl Iterator<Item = Action> {
    let path = workspace.to_string();
    let text = text.to_string();
    (0..9).map(move |case| {
        let (path, file) = (path.clone(), Some(text.clone()));
        match case {
            0 => ("stage", git_stage(path, file)),
            1 => ("unstage", git_unstage(path, file)),
            2 => ("discard", git_discard(path, file)),
            3 => (
                "stage untracked",
                git_stage_area(path, GitChangeArea::Untracked, file),
            ),
            4 => (
                "stage unstaged",
                git_stage_area(path, GitChangeArea::Unstaged, file),
            ),
            5 => (
                "unstage staged",
                git_unstage_area(path, GitChangeArea::Staged, file),
            ),
            6 => (
                "discard untracked",
                git_discard_area(path, GitChangeArea::Untracked, file),
            ),
            7 => (
                "discard unstaged",
                git_discard_area(path, GitChangeArea::Unstaged, file),
            ),
            _ => (
                "discard staged",
                git_discard_area(path, GitChangeArea::Staged, file),
            ),
        }
    })
}

fn init_repository(path: &Path) -> Repository {
    let repo = Repository::init(path).unwrap();
    let mut config = repo.config().unwrap();
    config.set_str("user.name", "Test").unwrap();
    config.set_str("user.email", "test@example.com").unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    repo
}

fn commit_index(repo: &Repository) -> Oid {
    let tree = repo.index().unwrap().write_tree().unwrap();
    let tree = repo.find_tree(tree).unwrap();
    let signature = Signature::now("Test", "test@example.com").unwrap();
    let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
    let parents = parent.iter().collect::<Vec<_>>();
    repo.commit(Some("HEAD"), &signature, &signature, "c", &tree, &parents)
        .unwrap()
}

fn read_files(root: &Path, directory: &Path, files: &mut BTreeMap<Vec<u8>, Vec<u8>>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        if entry.file_name() == ".git" {
            continue;
        }
        if entry.file_type().unwrap().is_dir() {
            read_files(root, &entry.path(), files);
        } else if entry.file_type().unwrap().is_file() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().as_os_str();
            files.insert(
                name.as_encoded_bytes().to_vec(),
                std::fs::read(&path).unwrap(),
            );
        }
    }
}

#[test]
fn a_real_replacement_character_name_keeps_working() {
    let fixture = Fixture::new();
    let workspace = fixture.workspace();
    let name = GENUINE.as_bytes();
    let text = || Some(GENUINE.to_string());
    fixture.write(GENUINE, "one\n");

    git_stage(workspace.clone(), text()).unwrap();
    assert!(fixture.index_has(name));
    git_unstage(workspace.clone(), text()).unwrap();
    assert!(!fixture.index_has(name));
    git_discard(workspace.clone(), text()).unwrap();
    assert_eq!(fixture.on_disk(name), None);

    fixture.write(GENUINE, "one\n");
    fixture.commit();
    fixture.write(GENUINE, "two\n");
    fixture.write("normal.txt", "changed\n");
    git_discard(workspace.clone(), text()).unwrap();
    assert_eq!(fixture.on_disk(name).as_deref(), Some("one\n"));
    assert_eq!(fixture.on_disk(b"normal.txt").as_deref(), Some("changed\n"));
    std::fs::remove_file(fixture.root.path().join(GENUINE)).unwrap();
    git_stage(workspace.clone(), text()).unwrap();
    assert!(!fixture.index_has(name));
    git_unstage(workspace, text()).unwrap();
    assert!(fixture.index_has(name));
}

#[test]
fn a_tracked_name_with_the_same_text_blocks_single_file_actions() {
    let fixture = Fixture::new();
    fixture.add_index_name(ODD, "tracked\n");
    fixture.write(GENUINE, "precious\n");

    fixture.assert_all_refuse(&fixture.workspace(), GENUINE);
}

#[test]
fn a_name_that_is_gone_never_reads_as_staged() {
    let fixture = Fixture::new();
    let before = fixture.snapshot();
    let workspace = fixture.workspace();
    let text = || Some(GENUINE.to_string());

    let error = git_stage(workspace.clone(), text()).unwrap_err();
    assert!(error.context.contains("no longer there"));
    git_unstage(workspace.clone(), text()).unwrap();
    git_discard(workspace, text()).unwrap();
    assert!(fixture.snapshot() == before);
}

#[test]
fn a_looked_up_name_cannot_leave_the_workspace() {
    let fixture = Fixture::new();
    let outside = format!("../{GENUINE}");
    for (action, result) in every_action(&fixture.workspace(), &outside) {
        result.expect_err(action);
    }
}

#[cfg(target_os = "linux")]
#[path = "exact_file_names_linux_tests.rs"]
mod linux;

#[cfg(unix)]
#[path = "backslash_file_names_tests.rs"]
mod backslash;
