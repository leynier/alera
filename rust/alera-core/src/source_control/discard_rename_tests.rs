//! Discarding a renamed file by one of its names gives the old name back.

use super::action_scope_tests::{some, Checkout};
use super::*;

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";

fn renamed(old: &str, new: &str, content: &str) -> Checkout {
    let checkout = Checkout::new(false, &["src/keep.txt", "lib/keep.txt"]);
    checkout.write(old, TEXT);
    checkout.commit_all();
    std::fs::remove_file(checkout.root.join(old)).unwrap();
    checkout.write(new, content);
    checkout.write("other.txt", "new work");
    checkout
}

fn discards(checkout: &Checkout, text: &str) -> [Box<dyn Fn() -> Result<(), GitError>>; 2] {
    let (path, text) = (checkout.path(), text.to_string());
    let (other_path, other_text) = (path.clone(), text.clone());
    [
        Box::new(move || git_discard_area(path.clone(), GitChangeArea::Unstaged, some(&text))),
        Box::new(move || git_discard(other_path.clone(), some(&other_text))),
    ]
}

#[test]
fn both_names_are_handled_by_one_request() {
    let edited = TEXT.replace("four", "4");
    for (old, new, texts) in [
        (
            "src/a.txt",
            "src/b.txt",
            vec!["src/a.txt", "src/b.txt", "src"],
        ),
        (
            "lib/a.txt",
            "src/a.txt",
            vec!["lib/a.txt", "src/a.txt", "src", "lib"],
        ),
    ] {
        for content in [TEXT, edited.as_str()] {
            for text in texts.clone() {
                for form in 0..2 {
                    let checkout = renamed(old, new, content);
                    let entries = git_status(checkout.path()).unwrap().entries;
                    assert!(entries
                        .iter()
                        .any(|entry| entry.old_path.as_deref() == Some(old)));
                    let index = checkout.index();
                    discards(&checkout, text)[form]().unwrap();
                    let label = format!("{old} {new} {text} {form}");
                    assert_eq!(checkout.content(old).as_deref(), Some(TEXT), "{label}");
                    // A folder names only the files listed in it, so the file that
                    // was moved out of it stays.
                    let stays = (text == "lib").then_some(content);
                    assert_eq!(checkout.content(new).as_deref(), stays, "{label}");
                    assert_eq!(checkout.content("other.txt").as_deref(), Some("new work"));
                    assert!(checkout.index() == index);
                }
            }
        }
    }
}

#[test]
fn a_staged_rename_goes_back_only_to_its_staged_content() {
    let checkout = renamed("src/a.txt", "src/b.txt", TEXT);
    git_stage(checkout.path(), some("src/b.txt")).unwrap();
    git_stage(checkout.path(), some("src/a.txt")).unwrap();
    checkout.write("src/b.txt", "edited");
    let index = checkout.index();
    for discard in discards(&checkout, "src/b.txt") {
        discard().unwrap();
        assert_eq!(checkout.content("src/b.txt").as_deref(), Some(TEXT));
        assert_eq!(checkout.content("src/a.txt"), None);
        assert!(checkout.index() == index);
    }
}

#[test]
fn a_taken_old_name_is_never_overwritten() {
    // The old name is a folder now, or its folder is a file.
    for (old, taken) in [("src/a.txt", "src/a.txt/new.txt"), ("deep/a.txt", "deep")] {
        for form in 0..2 {
            let checkout = renamed(old, "b.txt", TEXT);
            let _ = std::fs::remove_dir(checkout.root.join("deep"));
            checkout.write(taken, "new work");
            let before = (checkout.index(), checkout.disk());
            discards(&checkout, "b.txt")[form]().unwrap_err();
            assert!(
                (checkout.index(), checkout.disk()) == before,
                "{old} {form}"
            );
        }
    }
    // Another file has the old name: the row is stale and names no rename.
    let checkout = renamed("src/a.txt", "src/b.txt", TEXT);
    checkout.write("src/a.txt", "new work");
    let before = (checkout.index(), checkout.disk());
    let result = git_discard_area(checkout.path(), GitChangeArea::Unstaged, some("src/b.txt"));
    println!("stale row: {result:?}");
    assert!((checkout.index(), checkout.disk()) == before);
}

#[test]
fn a_file_moved_in_from_outside_the_workspace_is_kept() {
    let checkout = renamed("lib/a.txt", "src/a.txt", TEXT);
    let workspace = checkout.root.join("src").to_str().unwrap().to_string();
    let before = (checkout.index(), checkout.disk());
    for text in [some("a.txt"), None] {
        for result in [
            git_discard_area(workspace.clone(), GitChangeArea::Unstaged, text.clone()),
            git_discard(workspace.clone(), text.clone()),
        ] {
            let error = result.unwrap_err();
            assert!(error.context.contains("\"a.txt\""), "{}", error.context);
            assert!((checkout.index(), checkout.disk()) == before);
        }
    }
    // Moved out: its old name comes back, and the file outside stays.
    let checkout = renamed("src/a.txt", "lib/a.txt", TEXT);
    let before = checkout.disk();
    let area = GitChangeArea::Unstaged;
    git_discard_area(workspace_of(&checkout), area, some("a.txt")).unwrap();
    checkout.assert_only_changed(&before, "src/a.txt");
}

fn workspace_of(checkout: &Checkout) -> String {
    checkout.root.join("src").to_str().unwrap().to_string()
}
