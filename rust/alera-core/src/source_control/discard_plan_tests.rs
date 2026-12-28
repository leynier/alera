//! A discard changes only the files its request names, and never a staged change
//! that nobody edited.

use super::action_scope_recovery_tests::add_submodule;
use super::action_scope_tests::{some, Checkout};
use super::*;

/// Such a staged change, with [content] in the file afterwards. Returns the name
/// of that file.
fn replaced_place(folder_in_head: bool, content: &str) -> (Checkout, &'static str) {
    let committed: &[&str] = match folder_in_head {
        true => &["place/a.txt", "place/sub/b.txt", "other.txt"],
        false => &["place", "other.txt"],
    };
    let checkout = Checkout::new(false, committed);
    checkout.write(".gitignore", "*.log\n");
    checkout.commit_all();
    let place = checkout.root.join("place");
    let file = if folder_in_head {
        std::fs::remove_dir_all(place).unwrap();
        "place"
    } else {
        std::fs::remove_file(place).unwrap();
        checkout.write("place/sub/b.txt", "staged too");
        "place/a.txt"
    };
    checkout.write(file, "staged");
    git_stage(checkout.path(), None).unwrap();
    checkout.write(file, content);
    if !folder_in_head {
        checkout.write("place/ignored.log", "ignored work");
    }
    checkout.write("other.txt", "other work");
    checkout.write("new.txt", "new work");
    (checkout, file)
}

#[test]
fn a_discard_gives_the_staged_content_back_or_keeps_the_file() {
    let mut wrong = Vec::new();
    for folder_in_head in [true, false] {
        for content in ["edited work", "staged"] {
            for form in 0..5 {
                let (checkout, file) = replaced_place(folder_in_head, content);
                let (index, mut expected) = (checkout.index(), checkout.disk());
                let (path, area) = (checkout.path(), GitChangeArea::Unstaged);
                let result = match form {
                    0 => git_discard_area(path, area, some(file)),
                    1 => git_discard(path, some(file)),
                    2 => git_discard_area(path, area, some("place")),
                    3 => git_discard_area(path, area, None),
                    _ => git_discard(path, None),
                };
                let mut expect = |name: &str, content: Option<&str>| {
                    let name = [b"one/two/", name.as_bytes()].concat();
                    match content {
                        Some(content) => expected.insert(name, content.into()),
                        None => expected.remove(&name),
                    };
                };
                let is_kept = folder_in_head && content != "staged";
                if !is_kept {
                    expect(file, Some("staged"));
                }
                if form >= 3 {
                    expect("other.txt", Some("old"));
                }
                if form == 4 {
                    expect("new.txt", None);
                }
                if result.is_err() != is_kept
                    || checkout.disk() != expected
                    || checkout.index() != index
                {
                    wrong.push(format!(
                        "folder in head {folder_in_head}, {content}, form {form}: {result:?}, disk {}, index {}",
                        checkout.disk() == expected,
                        checkout.index() == index
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

/// Both forms of a request for [text].
fn discard(checkout: &Checkout, area: Option<GitChangeArea>, text: &str) -> Result<(), GitError> {
    match area {
        Some(area) => git_discard_area(checkout.path(), area, some(text)),
        None => git_discard(checkout.path(), some(text)),
    }
}

#[test]
fn a_folder_stands_for_the_files_listed_in_it() {
    for area in [Some(GitChangeArea::Unstaged), None] {
        let checkout = Checkout::new(false, &["from/keep.txt", "to/keep.txt"]);
        checkout.write("from/a.txt", TEXT);
        checkout.commit_all();
        std::fs::remove_file(checkout.root.join("from/a.txt")).unwrap();
        let moved = TEXT.replace("four", "new work");
        checkout.write("to/b.txt", &moved);
        let entries = git_status(checkout.path()).unwrap().entries;
        assert_eq!(entries[0].old_path.as_deref(), Some("from/a.txt"));

        discard(&checkout, area, "from").unwrap();
        assert_eq!(checkout.content("from/a.txt").as_deref(), Some(TEXT));
        assert_eq!(checkout.content("to/b.txt"), Some(moved), "{area:?}");
    }
}

#[test]
fn a_file_does_not_stand_for_the_folder_in_its_place() {
    for area in [Some(GitChangeArea::Unstaged), None] {
        let checkout = Checkout::new(false, &["place"]);
        std::fs::remove_file(checkout.root.join("place")).unwrap();
        checkout.write("place/new.txt", "new work");
        let before = (checkout.index(), checkout.disk());
        let error = discard(&checkout, area, "place").unwrap_err();
        assert!(error.context.contains("\"place\""), "{}", error.context);
        assert!((checkout.index(), checkout.disk()) == before, "{area:?}");
    }
    // The section of new files lists only those in the folder.
    let checkout = Checkout::new(false, &["place"]);
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    checkout.write("place/new.txt", "new");
    discard(&checkout, Some(GitChangeArea::Untracked), "place").unwrap();
    discard(&checkout, Some(GitChangeArea::Unstaged), "place").unwrap();
    assert_eq!(checkout.content("place").as_deref(), Some("old"));

    // The same with a deletion that is staged.
    let checkout = Checkout::new(false, &["place"]);
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    git_stage(checkout.path(), None).unwrap();
    checkout.write("place/new.txt", "new work");
    let before = (checkout.index(), checkout.disk());
    discard(&checkout, None, "place").unwrap_err();
    assert!((checkout.index(), checkout.disk()) == before);
}

#[test]
fn a_submodule_keeps_the_files_that_git_ignores() {
    let checkout = Checkout::new(false, &["a.txt"]);
    let child = add_submodule(&checkout, "sub");
    child.write("local.txt", "tracked for now");
    child.write("folder/local.txt", "tracked for now");
    child.commit_all();
    git_stage(checkout.path(), None).unwrap();
    git_commit(checkout.path(), "next".to_string()).unwrap();
    for name in ["local.txt", "folder/local.txt"] {
        std::fs::remove_file(child.root.join(name)).unwrap();
    }
    std::fs::remove_dir(child.root.join("folder")).unwrap();
    let repo = child.repo();
    let mut index = repo.index().unwrap();
    index.remove_path(Path::new("local.txt")).unwrap();
    index.remove_path(Path::new("folder/local.txt")).unwrap();
    index.write().unwrap();
    child.write(".gitignore", "local.txt\nfolder\n");
    let next = child.commit_all();
    for (name, content) in [("local.txt", "ignored work"), ("folder", "ignored work")] {
        child.write(name, content);
        checkout.write("a.txt", "edited work");
        checkout.write("new.txt", "new work");
        let before = checkout.disk();
        for text in [some("sub"), None] {
            let error = git_discard(checkout.path(), text).unwrap_err();
            assert!(error.context.contains("Nothing was discarded."));
            assert!(checkout.disk() == before, "{name}");
            assert_eq!(child.repo().head().unwrap().target(), Some(next));
        }
        std::fs::remove_file(child.root.join(name)).unwrap();
    }
    child.write("other.txt", "new");
    std::fs::remove_file(child.root.join("other.txt")).unwrap();
    git_discard(checkout.path(), some("sub")).unwrap();
    assert_eq!(
        child.content("local.txt").as_deref(),
        Some("tracked for now")
    );
}

#[test]
fn a_kept_file_keeps_its_place() {
    // Another repository is in the place of a deleted file.
    let checkout = Checkout::new(false, &["place", "a.txt"]);
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    let inner = Checkout {
        outer: tempfile::tempdir().unwrap(),
        root: checkout.root.join("place/inner"),
    };
    std::fs::create_dir_all(&inner.root).unwrap();
    inner.initialize(false, &[]);
    inner.write("new.txt", "work of another repository");
    checkout.write("a.txt", "edited");
    let mut expected = checkout.everything();
    let error = git_discard(checkout.path(), None).unwrap_err();
    for name in ["\"place\"", "\"place/inner\""] {
        assert!(error.context.contains(name), "{}", error.context);
    }
    let index = b"one/two/.git/index".to_vec();
    expected.insert(b"one/two/a.txt".to_vec(), b"old".to_vec());
    expected.insert(index.clone(), checkout.everything()[&index].clone());
    assert!(checkout.everything() == expected);

    // A renamed file that cannot go back stands in the place of another one.
    let checkout = Checkout::new(false, &["place"]);
    checkout.write("old.txt", TEXT);
    checkout.commit_all();
    for name in ["place", "old.txt"] {
        std::fs::remove_file(checkout.root.join(name)).unwrap();
    }
    let moved = TEXT.replace("four", "new work");
    checkout.write("place/moved.txt", &moved);
    checkout.write(".git/info/exclude", "*.log\n");
    checkout.write("old.txt/x.log", "ignored work");
    let before = checkout.disk();
    git_discard(checkout.path(), None).unwrap_err();
    assert!(checkout.disk() == before);
}
