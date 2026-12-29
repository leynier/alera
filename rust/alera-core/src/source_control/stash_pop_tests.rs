//! A pop refuses where a new file of the stash has no place. And when it does
//! not, it drops the stash only after every file of it was found.

use std::os::unix::fs::{symlink, PermissionsExt};

use super::super::stash_unsaved_files_tests::{assert_refused, checkout};
use super::*;
use crate::git::{apply_handoff_stash, stash_for_handoff, stash_pop};
use crate::source_control::action_scope_tests::Checkout;

/// As any tool can save it: with all new files, and without a check.
fn save(checkout: &Checkout) {
    let signature = Signature::now("Test", "test@example.com").unwrap();
    let flags = Some(git2::StashFlags::INCLUDE_UNTRACKED);
    let mut repo = checkout.repo();
    repo.stash_save(&signature, "test", flags).unwrap();
}

fn remove(checkout: &Checkout, name: &str) {
    std::fs::remove_file(checkout.root.join(name)).unwrap();
}

fn stashes(checkout: &Checkout) -> Vec<String> {
    let stashes = git_list_stashes(checkout.path()).unwrap();
    stashes.into_iter().map(|stash| stash.oid).collect()
}

fn is_there(checkout: &Checkout, name: &str) -> bool {
    checkout.root.join(name).symlink_metadata().is_ok()
}

/// A stash whose new file [1] has no place in the checkout.
type Shape = (Checkout, &'static str);

fn in_a_folder_that_was_a_file() -> Vec<Shape> {
    let shapes = [("q", "q/a", "q/s"), ("a/b/q", "a/b/q/a", "a/b/q/d/s")];
    let shapes = shapes.map(|(file, staged, new)| {
        let checkout = checkout(&[file]);
        remove(&checkout, file);
        checkout.write(staged, "staged work");
        git_stage(checkout.path(), None).unwrap();
        remove(&checkout, staged);
        checkout.write(new, "new work");
        save(&checkout);
        (checkout, new)
    });
    shapes.into()
}

fn that_was_a_folder() -> Vec<Shape> {
    let mut shapes = Vec::new();
    for (file, new) in [("p/a", "p"), ("a/b/p/d/a", "a/b/p")] {
        for is_link in [false, true] {
            let checkout = checkout(&[file]);
            std::fs::remove_dir_all(checkout.root.join(new)).unwrap();
            match is_link {
                true => {
                    let target = checkout.root.join("keep.txt");
                    symlink(target, checkout.root.join(new)).unwrap();
                }
                false => checkout.write(new, "new work"),
            }
            save(&checkout);
            shapes.push((checkout, new));
        }
    }
    shapes
}

fn that_was_committed_later() -> Vec<Shape> {
    let contents = [("new work\n", "later work\n"), ("\0new\0", "\0later\0")];
    let shapes = contents.map(|(new, later)| {
        let checkout = checkout(&[]);
        checkout.write("new", new);
        save(&checkout);
        checkout.write("new", later);
        checkout.commit_all();
        (checkout, "new")
    });
    shapes.into()
}

fn that_was_taken_out_of_the_index() -> Vec<Shape> {
    let checkout = checkout(&["folder/a"]);
    git_in_dir(&checkout.root, &["rm", "-q", "--cached", "folder/a"]).unwrap();
    std::fs::create_dir_all(checkout.root.join("folder")).unwrap();
    let _ = std::fs::remove_file(checkout.root.join("folder/a"));
    symlink("nowhere", checkout.root.join("folder/a")).unwrap();
    save(&checkout);
    vec![(checkout, "folder/a")]
}

fn in_the_place_of_a_changed_one() -> Vec<Shape> {
    let checkout = checkout(&["folder/a"]);
    std::fs::remove_dir_all(checkout.root.join("folder")).unwrap();
    checkout.write("folder", "staged work");
    git_stage(checkout.path(), None).unwrap();
    remove(&checkout, "folder");
    checkout.write("folder/new", "new work");
    save(&checkout);
    vec![(checkout, "folder/new")]
}

fn assert_pops_refuse(shapes: Vec<Shape>) {
    for (checkout, new) in shapes {
        assert_refused(&checkout, &[new], || git_stash_pop(checkout.path(), 0));
        assert_refused(&checkout, &[new], || stash_pop(&checkout.path()));
        assert_eq!(stashes(&checkout).len(), 1);
    }
}

#[test]
fn a_pop_refuses_a_new_file_in_a_folder_that_was_a_file() {
    assert_pops_refuse(in_a_folder_that_was_a_file());
}

#[test]
fn a_pop_refuses_a_new_file_that_was_a_folder() {
    assert_pops_refuse(that_was_a_folder());
}

#[test]
fn a_pop_refuses_a_new_file_that_was_committed_later() {
    assert_pops_refuse(that_was_committed_later());
}

#[test]
fn a_pop_refuses_a_new_file_that_was_taken_out_of_the_index() {
    assert_pops_refuse(that_was_taken_out_of_the_index());
}

#[test]
fn a_pop_refuses_a_new_file_in_the_place_of_a_changed_one() {
    assert_pops_refuse(in_the_place_of_a_changed_one());
}

#[test]
fn a_stash_stays_while_a_file_of_it_is_missing() {
    let shapes = [
        in_a_folder_that_was_a_file(),
        that_was_a_folder(),
        that_was_committed_later(),
        that_was_taken_out_of_the_index(),
        in_the_place_of_a_changed_one(),
    ];
    for with_index in [false, true] {
        for (checkout, new) in shapes.iter().flatten() {
            let checkout = crate::source_control::discard_plan_random_tests::copy(checkout);
            let before = stashes(&checkout);
            let mut options = StashApplyOptions::new();
            if with_index {
                options.reinstantiate_index();
            }
            let stash = Oid::from_str(&before[0]).unwrap();
            // Without the check before it, whatever libgit2 makes of it.
            let error = apply_then_drop(&mut checkout.repo(), stash, &mut options).unwrap_err();
            assert_eq!(stashes(&checkout), before, "{new} {}", error.context);
            assert!(
                error.context.ends_with("The stash was kept."),
                "{}",
                error.context
            );
            if error.context.starts_with("The stash was applied") {
                assert!(
                    error.context.contains(&format!("\"{new}\"")),
                    "{}",
                    error.context
                );
            }
        }
    }
}

#[test]
fn a_pop_drops_its_own_stash_when_every_file_is_back() {
    let checkout = checkout(&["edited", "gone", "run.sh", "kind"]);
    checkout.write(".gitattributes", "*.crlf text eol=crlf\n*.auto text=auto\n");
    checkout.write("a.crlf", "one\ntwo\n");
    checkout.commit_all();
    checkout.write("edited", "edited work");
    remove(&checkout, "gone");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(checkout.root.join("run.sh"), mode.clone()).unwrap();
    checkout.write("a.crlf", "one\r\ntwo\r\nthree\r\n");
    checkout.write("new.crlf", "one\r\n");
    checkout.write("new.auto", "one\r\ntwo\n");
    checkout.write("new/run.sh", "new work");
    std::fs::set_permissions(checkout.root.join("new/run.sh"), mode).unwrap();
    symlink("nowhere", checkout.root.join("new-link")).unwrap();
    for by_git in [false, true] {
        if by_git {
            // libgit2 refuses this one when it saved the stash itself.
            remove(&checkout, "kind");
            symlink("nowhere", checkout.root.join("kind")).unwrap();
        }
        match by_git {
            true => drop(git_in_dir(&checkout.root, &["stash", "push", "-q", "-u"]).unwrap()),
            false => save(&checkout),
        }
        let before = stashes(&checkout);
        checkout.write("keep.txt", "work on top");
        save(&checkout);
        let newest = stashes(&checkout).remove(0);
        git_stash_pop(checkout.path(), 1).unwrap();
        assert_eq!(stashes(&checkout), [newest], "{before:?}");
        assert_eq!(checkout.content("edited").as_deref(), Some("edited work"));
        for name in ["new.crlf", "new.auto", "new/run.sh", "new-link"] {
            assert!(is_there(&checkout, name), "{name}");
        }
        assert_eq!(checkout.root.join("kind").is_symlink(), by_git);
        assert!(!is_there(&checkout, "gone"));
        git_in_dir(&checkout.root, &["stash", "drop", "-q"]).unwrap();
    }
}

#[test]
fn a_merged_file_and_a_recorded_conflict_are_there() {
    let lines = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
    for (later, is_conflict) in [
        (lines.replace('9', "nine"), false),
        (lines.replace('1', "I"), true),
    ] {
        let checkout = checkout(&[]);
        checkout.write("file", lines);
        checkout.commit_all();
        checkout.write("file", &lines.replace('1', "one"));
        checkout.write("new", "new work");
        save(&checkout);
        checkout.write("file", &later);
        checkout.commit_all();
        git_stash_pop(checkout.path(), 0).unwrap();
        assert!(stashes(&checkout).is_empty());
        let content = checkout.content("file").unwrap();
        assert!(content.contains("one\n"), "{content}");
        assert_eq!(content.contains("nine\n"), !is_conflict);
        assert_eq!(
            checkout.repo().index().unwrap().has_conflicts(),
            is_conflict
        );
        assert_eq!(checkout.content("new").as_deref(), Some("new work"));
    }
}

#[test]
fn git_itself_brings_back_a_new_file_that_was_a_folder() {
    let checkout = checkout(&["p/a"]);
    std::fs::remove_dir_all(checkout.root.join("p")).unwrap();
    checkout.write("p", "new work");
    let stash = stash_for_handoff(&checkout.path()).unwrap().unwrap();
    apply_handoff_stash(&checkout.path(), &stash).unwrap();
    assert_eq!(checkout.content("p").as_deref(), Some("new work"));
    assert_eq!(stashes(&checkout), [stash]);
}

#[test]
fn a_popped_stash_does_not_come_back_with_the_next_one() {
    for count in [1, 3] {
        let checkout = checkout(&["a"]);
        for number in 0..count {
            checkout.write(&format!("new{number}"), "work");
            save(&checkout);
        }
        for _ in 0..count {
            git_stash_pop(checkout.path(), 0).unwrap();
        }
        assert_eq!(stashes(&checkout).len(), 0);
        save(&checkout);
        assert_eq!(stashes(&checkout).len(), 1);
    }
}
