//! What a pop says when it did not end as a person expects.

use super::*;
use crate::source_control::transfer_stash::other_programs::OTHER_PROGRAM;

/// Another program drops the newest stash after this pop applied it.
fn pop_while_it_is_dropped(checkout: &Checkout) -> Result<(), GitError> {
    let root = checkout.root.clone();
    OTHER_PROGRAM.set(Some(Box::new(move |point| {
        if point == During::Applied {
            git_in_dir(&root, &["stash", "drop", "-q"]).unwrap();
        }
    })));
    let result = git_stash_pop(checkout.path(), 0, None);
    OTHER_PROGRAM.set(None);
    result
}

#[test]
fn a_conflict_is_named_when_another_program_dropped_the_stash() {
    let checkout = stashed_before(|it| it.write("file", &LINES.replace('1', "I")));
    let error = pop_while_it_is_dropped(&checkout).unwrap_err();
    for part in [
        "The stash was applied",
        "\"file\"",
        "another program dropped it",
    ] {
        assert!(error.context.contains(part), "{part} {}", error.context);
    }
    assert!(
        !error.context.contains("git stash drop"),
        "{}",
        error.context
    );
    assert_clean_files_are_back(&checkout);
}

#[test]
fn a_pop_is_done_when_another_program_dropped_the_same_stash() {
    let checkout = stashed_before(|it| it.write("file", &LINES.replace('9', "nine")));
    pop_while_it_is_dropped(&checkout).unwrap();
    assert!(stashes(&checkout).is_empty());
    assert_clean_files_are_back(&checkout);
}

#[test]
fn a_pop_says_that_its_new_files_are_already_here() {
    let checkout = checkout(&["edited"]);
    checkout.write("edited", "edited work");
    checkout.write("new", "new work");
    save(&checkout);
    checkout.write("new", "new work");
    assert_refused(&checkout, &["new"], || {
        git_stash_pop(checkout.path(), 0, None)
    });
    let error = git_stash_pop(checkout.path(), 0, None).unwrap_err();
    assert!(
        error.context.contains("with the same content"),
        "{}",
        error.context
    );

    // Other content of the same name is somebody's work.
    checkout.write("new", "other work");
    let error = git_stash_pop(checkout.path(), 0, None).unwrap_err();
    assert!(
        !error.context.contains("the same content"),
        "{}",
        error.context
    );
    remove(&checkout, "new");
    git_stash_pop(checkout.path(), 0, None).unwrap();
    assert_clean_files_are_back(&checkout);
}

#[test]
fn line_endings_that_were_set_after_the_stash_do_not_count_as_missing() {
    let checkout = checkout(&["file"]);
    checkout.write("file", "one\r\ntwo\nthree\n");
    checkout.write("new", "one\r\ntwo\n");
    save(&checkout);
    checkout.write(".gitattributes", "* text eol=crlf\n");
    git_in_dir(&checkout.root, &["add", ".gitattributes"]).unwrap();
    git_in_dir(&checkout.root, &["commit", "-qm", "attributes"]).unwrap();
    git_stash_pop(checkout.path(), 0, None).unwrap();
    assert!(stashes(&checkout).is_empty());
    let lines = |name: &str| checkout.content(name).unwrap().replace("\r\n", "\n");
    assert_eq!(lines("file"), "one\ntwo\nthree\n");
    assert_eq!(lines("new"), "one\ntwo\n");
}

#[test]
fn a_pop_compares_names_as_the_disk_may_do() {
    for (file, new) in [
        ("Q", "q/s"),
        ("P/a", "p"),
        ("A.txt", "a.txt"),
        ("Ä.txt", "ä.txt"),
    ] {
        for ignores_case in [true, false] {
            let checkout = checkout(&[file]);
            std::fs::rename(
                checkout.root.join(file),
                checkout.outer.path().join("moved"),
            )
            .unwrap();
            let _ = std::fs::remove_dir(checkout.root.join("P"));
            checkout.write(new, "new work");
            save(&checkout);
            let mut config = checkout.repo().config().unwrap();
            config.set_bool("core.ignorecase", ignores_case).unwrap();
            if ignores_case {
                assert_refused(&checkout, &[new], || stash_pop(&checkout.path()));
            } else {
                stash_pop(&checkout.path()).unwrap();
                assert_eq!(checkout.content(new).as_deref(), Some("new work"));
            }
        }
    }
}
