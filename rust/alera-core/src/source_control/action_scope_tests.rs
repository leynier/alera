//! An action changes only the file its request names, or it refuses and changes
//! nothing. Every case compares the whole index and every file on disk, and
//! runs in a repository two folders below its temporary folder.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::*;

type Files = BTreeMap<Vec<u8>, Vec<u8>>;

pub(super) struct Checkout {
    pub(super) outer: tempfile::TempDir,
    pub(super) root: PathBuf,
}

pub(super) fn raw(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

impl Checkout {
    pub(super) fn new(ignore_case: bool, tracked: &[&str]) -> Self {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().canonicalize().unwrap().join("one/two");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(outer.path().join("one/outside.txt"), "outside").unwrap();
        let checkout = Self { outer, root };
        checkout.initialize(ignore_case, tracked);
        checkout
    }

    /// Names are committed case by case, before Git is told to ignore case.
    pub(super) fn initialize(&self, ignore_case: bool, tracked: &[&str]) {
        let repo = Repository::init(&self.root).unwrap();
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Test").unwrap();
        config.set_str("user.email", "test@example.com").unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        config.set_bool("core.ignorecase", false).unwrap();
        for name in ["keep.txt"].iter().chain(tracked) {
            self.write(name, "old");
        }
        self.commit_all();
        config.set_bool("core.ignorecase", ignore_case).unwrap();
    }

    pub(super) fn repo(&self) -> Repository {
        Repository::open(&self.root).unwrap()
    }

    pub(super) fn path(&self) -> String {
        self.root.to_str().unwrap().to_string()
    }

    pub(super) fn write(&self, name: impl AsRef<Path>, content: &str) {
        let path = self.root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub(super) fn commit_all(&self) -> Oid {
        let repo = self.repo();
        let mut index = repo.index().unwrap();
        index
            .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = Signature::now("Test", "test@example.com").unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        repo.commit(Some("HEAD"), &signature, &signature, "c", &tree, &parents)
            .unwrap()
    }

    pub(super) fn index(&self) -> Files {
        let repo = self.repo();
        let index = repo.index().unwrap();
        index
            .iter()
            .map(|entry| (entry.path, entry.id.as_bytes().to_vec()))
            .collect()
    }

    /// Every file from the outer folder on, without what Git keeps for itself.
    pub(super) fn disk(&self) -> Files {
        let mut files = self.everything();
        files.retain(|name, _| !name.windows(6).any(|part| part == b"/.git/"));
        files
    }

    pub(super) fn everything(&self) -> Files {
        fn read(root: &Path, folder: &Path, files: &mut Files) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().as_os_str();
                if let Ok(link) = std::fs::read_link(&path) {
                    let target = link.as_os_str().as_bytes().to_vec();
                    files.insert(name.as_bytes().to_vec(), target);
                } else if path.is_dir() {
                    read(root, &path, files);
                } else {
                    files.insert(name.as_bytes().to_vec(), std::fs::read(&path).unwrap());
                }
            }
        }
        let mut files = Files::new();
        read(self.outer.path(), self.outer.path(), &mut files);
        files
    }

    pub(super) fn content(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.root.join(name)).ok()
    }

    /// Runs each form of every action on [text] and expects no change at all.
    pub(super) fn assert_nothing_changes(&self, text: &str, refuses: bool) {
        let before = (self.index(), self.disk());
        for (action, result) in every_action(&self.path(), text) {
            assert_eq!(result.is_err(), refuses, "{action} {text:?}: {result:?}");
            assert!((self.index(), self.disk()) == before, "{action} {text:?}");
        }
    }

    /// Checks that only [name] differs from [before] on disk.
    pub(super) fn assert_only_changed(&self, before: &Files, name: &str) {
        let after = self.disk();
        let name = [b"one/two/", name.as_bytes()].concat();
        let changed = before
            .iter()
            .chain(&after)
            .filter(|(path, _)| before.get(*path) != after.get(*path))
            .map(|(path, _)| path.clone())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(changed.into_iter().collect::<Vec<_>>(), [name]);
    }
}

pub(super) fn every_action(path: &str, text: &str) -> Vec<(String, Result<(), GitError>)> {
    let file = || Some(text.to_string());
    let mut results = vec![
        ("stage".to_string(), git_stage(path.into(), file())),
        ("unstage".to_string(), git_unstage(path.into(), file())),
        ("discard".to_string(), git_discard(path.into(), file())),
    ];
    for area in [
        GitChangeArea::Untracked,
        GitChangeArea::Unstaged,
        GitChangeArea::Staged,
    ] {
        results.extend([
            (
                format!("stage {area:?}"),
                git_stage_area(path.into(), area, file()),
            ),
            (
                format!("unstage {area:?}"),
                git_unstage_area(path.into(), area, file()),
            ),
            (
                format!("discard {area:?}"),
                git_discard_area(path.into(), area, file()),
            ),
        ]);
    }
    results
}

pub(super) fn some(text: &str) -> Option<String> {
    Some(text.to_string())
}

#[test]
fn a_text_that_two_names_are_shown_as_is_refused() {
    for (name, other) in [
        ("src/a.txt", "src\\a.txt"),
        ("a/b/c.txt", "a\\b/c.txt"),
        ("x.txt", "\\x.txt"),
        ("x.txt", "\\/x.txt"),
        ("src", "src\\a.txt"),
        ("src/a.txt", "src/\\/a.txt"),
    ] {
        let checkout = Checkout::new(false, &[name]);
        checkout.write(name, "edited work");
        checkout.write(other, "new work");
        checkout.assert_nothing_changes(name, true);
    }
}

#[test]
fn a_file_is_never_taken_for_the_folder_it_is_in() {
    for name in ["src/\\", "src/\\/\\", "src/.\\."] {
        let checkout = Checkout::new(false, &["src/a.txt"]);
        checkout.write("src/a.txt", "edited work");
        checkout.write("src/new.txt", "new work");
        checkout.write(name, "new work");
        checkout.assert_nothing_changes("src", true);
    }
}

#[test]
fn one_name_with_a_separator_in_it_is_reached_exactly() {
    let (name, text) = ("src\\a.txt", "src/a.txt");
    let checkout = Checkout::new(false, &["src/b.txt", "tracked\\c.txt", "trackedc.txt"]);
    checkout.write("src/b.txt", "edited work");
    checkout.write("trackedc.txt", "edited work");
    checkout.write(name, "new");
    let before = checkout.disk();
    git_stage(checkout.path(), some(text)).unwrap();
    assert!(checkout.index().contains_key(name.as_bytes()));
    git_unstage(checkout.path(), some(text)).unwrap();
    assert!(checkout.disk() == before);
    git_discard(checkout.path(), some(text)).unwrap();
    checkout.assert_only_changed(&before, name);

    // The folder is only a part of that name.
    checkout.write("only\\new.txt", "new");
    let before = checkout.disk();
    git_discard(checkout.path(), some("only")).unwrap();
    checkout.assert_only_changed(&before, "only\\new.txt");

    checkout.write("tracked\\c.txt", "edited");
    let before = checkout.disk();
    git_discard(checkout.path(), some("tracked/c.txt")).unwrap();
    checkout.assert_only_changed(&before, "tracked\\c.txt");
    assert_eq!(checkout.content("tracked\\c.txt").as_deref(), Some("old"));
}

#[test]
fn a_request_without_a_file_name_changes_nothing() {
    let checkout = Checkout::new(false, &["a.txt", "b.txt", "src/c.txt"]);
    checkout.write("a.txt", "staged work");
    git_stage(checkout.path(), some("a.txt")).unwrap();
    checkout.write("b.txt", "edited work");
    checkout.write("src/new.txt", "new work");
    checkout.write("\\", "new work");
    let nested = checkout.root.join("src").to_str().unwrap().to_string();
    for text in [
        "",
        ".",
        "./",
        "././.",
        "/",
        "//",
        "\\",
        "\\\\",
        ".\\.",
        "..",
        "../two",
        ".git",
        "src/.GIT",
        ".git/HEAD",
    ] {
        checkout.assert_nothing_changes(text, true);
        let before = (checkout.index(), checkout.everything());
        for (action, result) in every_action(&nested, text) {
            assert!(result.is_err(), "{action} {text:?}");
        }
        assert!((checkout.index(), checkout.everything()) == before);
    }
    checkout.assert_nothing_changes("   ", false);
}

#[test]
fn an_action_makes_no_room_by_removing_other_files() {
    // A folder with new files stands where a file was, and the other way round.
    for (tracked, new) in [("place", "place/new.txt"), ("place/old.txt", "place")] {
        let checkout = Checkout::new(false, &[tracked]);
        let folder = checkout.root.join("place");
        if folder.is_dir() {
            std::fs::remove_dir_all(&folder).unwrap();
        } else {
            std::fs::remove_file(&folder).unwrap();
        }
        checkout.write(new, "new work");
        let before = (checkout.index(), checkout.disk());
        git_discard_area(checkout.path(), GitChangeArea::Unstaged, None).unwrap_err();
        let error = git_stage_area(checkout.path(), GitChangeArea::Untracked, None).unwrap_err();
        assert_eq!(
            error.context,
            format!("\"{new}\" takes the place of \"{tracked}\", which is deleted. Stage \"{tracked}\" first. Nothing was changed.")
        );
        assert!((checkout.index(), checkout.disk()) == before, "{tracked}");

        // One after the other, as the message says.
        git_stage_area(checkout.path(), GitChangeArea::Unstaged, some(tracked)).unwrap();
        git_stage_area(checkout.path(), GitChangeArea::Untracked, some(new)).unwrap();
        if !new.starts_with(tracked) {
            // Otherwise the text is also the folder, which covers both.
            let error = git_unstage(checkout.path(), some(tracked)).unwrap_err();
            let advice = format!("Unstage \"{new}\" first.");
            assert!(error.context.contains(&advice), "{}", error.context);
        }
        git_unstage(checkout.path(), some(new)).unwrap();
        git_unstage(checkout.path(), None).unwrap();
        assert!((checkout.index(), checkout.disk()) == before);

        // Together they are one step, in both directions.
        git_stage(checkout.path(), None).unwrap();
        assert!(checkout.index().contains_key(new.as_bytes()));
        git_unstage(checkout.path(), None).unwrap();
        assert!(checkout.index() == before.0);
        git_discard(checkout.path(), None).unwrap();
        assert_eq!(checkout.content(tracked).as_deref(), Some("old"));
        assert!(git_status(checkout.path()).unwrap().entries.is_empty());
    }
}

#[test]
fn a_section_removes_only_its_own_files() {
    for names in [
        &["\\"][..],
        &["\\\\"],
        &["\\/inner.txt"],
        &["\\", "a\\", "\\a", ".\\."],
    ] {
        let checkout = Checkout::new(false, &["a.txt"]);
        checkout.write("a.txt", "edited work");
        let expected = checkout.everything();
        for name in names {
            checkout.write(name, "new");
        }
        git_discard_area(checkout.path(), GitChangeArea::Untracked, None).unwrap();
        assert!(checkout.root.join(".git/HEAD").exists());
        assert!(checkout.everything() == expected, "{names:?}");
    }
}

#[test]
fn new_files_that_differ_in_case_are_removed_one_by_one() {
    for ignore_case in [false, true] {
        let checkout = Checkout::new(ignore_case, &[]);
        for name in ["A.txt", "a.txt", "Dir/x.txt", "dir/x.txt"] {
            checkout.write(name, "new work");
        }
        for name in ["a.txt", "Dir/x.txt"] {
            let before = checkout.disk();
            git_discard(checkout.path(), some(name)).unwrap();
            checkout.assert_only_changed(&before, name);
        }
        assert!(checkout.content("A.txt").is_some() && checkout.content("dir/x.txt").is_some());
    }
}

#[test]
fn tracked_files_that_differ_in_case_are_never_mixed_up() {
    let names = ["A.txt", "a.txt", "Dir/x.txt", "dir/y.txt"];
    for ignore_case in [false, true] {
        let checkout = Checkout::new(ignore_case, &names);
        for name in names {
            checkout.write(name, &format!("work on {name}"));
        }
        for name in names {
            if ignore_case {
                let before = (checkout.index(), checkout.disk());
                let results = every_action(&checkout.path(), name);
                assert!(results[0].1.is_err() && results[2].1.is_err(), "{name}");
                assert!((checkout.index(), checkout.disk()) == before);
            } else {
                let before = checkout.disk();
                git_discard(checkout.path(), some(name)).unwrap();
                checkout.assert_only_changed(&before, name);
            }
        }
    }
}

#[test]
fn whole_actions_leave_and_name_the_files_git_mixes_up() {
    let checkout = Checkout::new(true, &["A.txt", "a.txt", "Dir/x.txt", "dir/y.txt"]);
    for name in ["A.txt", "a.txt", "Dir/x.txt", "keep.txt"] {
        checkout.write(name, "work");
    }
    checkout.write("new.txt", "new");
    let index = checkout.index();
    let error = git_discard_area(checkout.path(), GitChangeArea::Untracked, None).unwrap_err();
    assert!(error.context.contains("Dir/x.txt"), "{}", error.context);
    assert_eq!(checkout.content("new.txt"), None);
    let error = git_discard(checkout.path(), None).unwrap_err();
    assert!(error.context.contains("a.txt"), "{}", error.context);
    assert_eq!(checkout.content("keep.txt").as_deref(), Some("old"));
    for name in ["A.txt", "a.txt", "Dir/x.txt"] {
        assert_eq!(checkout.content(name).as_deref(), Some("work"), "{name}");
    }
    git_stage(checkout.path(), None).unwrap_err();
    assert!(checkout.index() == index);
}

#[test]
fn a_move_between_folders_that_differ_in_case_is_refused() {
    let content = "one\ntwo\nthree\nfour\nfive\n";
    let checkout = Checkout::new(false, &["ws/keep.txt"]);
    checkout.write("ws/a.txt", content);
    checkout.commit_all();
    let mut config = checkout.repo().config().unwrap();
    config.set_bool("core.ignorecase", true).unwrap();
    std::fs::create_dir(checkout.root.join("WS")).unwrap();
    std::fs::rename(
        checkout.root.join("ws/a.txt"),
        checkout.root.join("WS/b.txt"),
    )
    .unwrap();
    let before = (checkout.index(), checkout.disk());
    git_stage(checkout.path(), None).unwrap_err();
    git_discard_area(checkout.path(), GitChangeArea::Unstaged, None).unwrap_err();
    assert!((checkout.index(), checkout.disk()) == before);
}

#[test]
fn staging_never_writes_over_another_entry() {
    for (tracked, name) in [("a.txt", "A.txt"), ("dir/y.txt", "Dir/n.txt")] {
        let checkout = Checkout::new(true, &[tracked]);
        checkout.write(name, "new work");
        let before = (checkout.index(), checkout.disk());
        git_stage(checkout.path(), some(name)).unwrap_err();
        git_stage(checkout.path(), None).unwrap_err();
        assert!((checkout.index(), checkout.disk()) == before, "{name}");
    }
}
