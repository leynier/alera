//! Attribute files that changed and were not staged. libgit2 reads them from the
//! checkout and from the index, and the comparison and a later read of the same
//! file have to agree.

use super::reference::reference_comparison;
use super::*;
use crate::source_control::git_commit_selected;

const TEXT: &str = "text with a line end\r\n";

type State = (&'static str, fn(&Checkout));

fn remove(checkout: &Checkout, name: &str) {
    fs::remove_file(checkout.full(name)).unwrap();
}

fn stage(checkout: &Checkout) {
    crate::source_control::git_stage(checkout.path(), None).unwrap();
}

const STATES: &[State] = &[
    ("unchanged", |_| {}),
    ("deleted", |checkout| remove(checkout, ".gitattributes")),
    ("deleted in a folder", |checkout| {
        remove(checkout, "src/.gitattributes")
    }),
    ("all deleted", |checkout| {
        remove(checkout, ".gitattributes");
        remove(checkout, "src/.gitattributes");
    }),
    ("a rule less", |checkout| {
        checkout.write(".gitattributes", "*.md text\n")
    }),
    ("a rule less in a folder", |checkout| {
        checkout.write("src/.gitattributes", "*.md text\n")
    }),
    ("a rule turned around", |checkout| {
        checkout.write(".gitattributes", "*.log -text\n")
    }),
    ("edited, staged and deleted", |checkout| {
        checkout.write(".gitattributes", "*.log text\n*.raw text\n");
        stage(checkout);
        remove(checkout, ".gitattributes");
    }),
    ("deleted and staged", |checkout| {
        remove(checkout, ".gitattributes");
        stage(checkout);
    }),
    ("new and not staged", |checkout| {
        checkout.write("src/deep/.gitattributes", "*.raw text\n")
    }),
    ("deleted, with rules of the repository", |checkout| {
        remove(checkout, ".gitattributes");
        checkout.write(".git/info/attributes", "*.raw text\n*.log -text\n");
    }),
];

/// Files before and after the attribute files in the order of the walk.
fn changed_checkout(state: &State) -> Checkout {
    let checkout = Checkout::new();
    checkout.write(".gitattributes", "*.log text\n");
    checkout.write("src/.gitattributes", "*.raw text\n");
    let tracked = ["-early.log", "later.log", "src/-early.raw", "src/later.raw"];
    for file in tracked {
        checkout.write(file, "short\n");
    }
    checkout.commit();
    state.1(&checkout);
    for (number, file) in tracked.iter().enumerate() {
        checkout.write(file, TEXT.repeat(4 + number));
    }
    for (number, file) in ["new.log", "src/new.raw", "src/deep/new.raw"]
        .iter()
        .enumerate()
    {
        checkout.write(file, TEXT.repeat(14 + number));
    }
    checkout
}

#[test]
fn a_file_is_stored_as_it_was_compared_after_its_attributes_changed() {
    for state in STATES {
        // The files are stored in the order of the walk and in the opposite one.
        let ways = [PRODUCTION, TINY, NOTHING_HELD].map(|limits| [(limits, false), (limits, true)]);
        for (limits, backwards) in ways.into_iter().flatten() {
            let checkout = changed_checkout(state);
            let path = checkout.path();
            let compared = compare(&path, None, limits).unwrap();
            let changes = || {
                compared
                    .kept
                    .changes
                    .iter()
                    .filter(|change| change.new.is_some())
            };
            for change in changes() {
                let patch = patch_text(&path, &compared.kept, change);
                assert!(patch.is_ok(), "{}: {}", state.0, change.shown_path());
            }
            let repo = checkout.repo();
            let mut stored = changes().collect::<Vec<_>>();
            if backwards {
                stored.reverse();
            }
            let mut files = compared.files(&repo);
            for change in stored {
                let file = change.shown_path();
                let entry = files.store(Path::new(&file)).unwrap_or_else(|error| {
                    panic!("{}, backwards {backwards}: {file}: {error:?}", state.0)
                });
                assert_eq!(entry.unwrap().id, change.new.as_ref().unwrap().id);
            }
            let expected = reference_comparison(&path, None, true, &mut |_| {}).unwrap();
            assert_eq!(
                as_json(&compared.comparison),
                as_json(&expected),
                "{}",
                state.0
            );
        }
    }
}

/// A file above the limit, and attributes that are deleted but not staged.
fn large_file_without_its_attributes() -> (Checkout, GitWorkspaceComparison) {
    let checkout = Checkout::new();
    checkout.write(".gitattributes", "* text=auto\n");
    checkout.commit();
    remove(&checkout, ".gitattributes");
    checkout.write("large.log", TEXT.repeat(200_000));
    let snapshot = git_workspace_comparison(checkout.path(), None).unwrap();
    (checkout, snapshot)
}

#[test]
fn deleted_attributes_do_not_stop_a_commit() {
    let (checkout, snapshot) = large_file_without_its_attributes();
    let files = vec!["large.log".to_string()];
    let commit = git_commit_selected(checkout.path(), snapshot, files, "chosen".into()).unwrap();
    let repo = checkout.repo();
    let commit = repo.find_commit(Oid::from_str(&commit).unwrap()).unwrap();
    let tree = commit.tree().unwrap();
    let stored = tree.get_path(Path::new("large.log")).unwrap().id();
    assert!(repo.find_blob(stored).unwrap().content() == TEXT.repeat(200_000).as_bytes());
    assert!(tree.get_path(Path::new(".gitattributes")).is_ok());
}

#[test]
fn deleted_attributes_do_not_stop_a_diff() {
    let (checkout, snapshot) = large_file_without_its_attributes();
    let file = "large.log".to_string();
    let diff = git_workspace_comparison_diff(checkout.path(), snapshot, file).unwrap();
    let mut lines = diff.files[0].lines.iter();
    assert!(lines.any(|line| line.text.starts_with("+text with a line end")));
}
