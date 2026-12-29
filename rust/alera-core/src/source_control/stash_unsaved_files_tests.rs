//! Stash, Stash Pop and the stash of a hand off refuse where Git would not keep
//! a file, and change nothing then. Everything else works as Git does it.

use std::os::unix::fs::symlink;

use super::super::action_scope_recovery_tests::{add_submodule, with_locked_folder};
use super::super::action_scope_tests::Checkout;
use super::*;
use crate::git::{apply_handoff_stash, stash_for_handoff, stash_pop};

pub(super) fn checkout(tracked: &[&str]) -> Checkout {
    let checkout = Checkout::new(false, tracked);
    checkout.write(".git/info/exclude", "*.log\n");
    checkout
}

fn add_repository(checkout: &Checkout, name: &str) {
    let inner = Checkout {
        outer: tempfile::tempdir().unwrap(),
        root: checkout.root.join(name),
    };
    std::fs::create_dir_all(&inner.root).unwrap();
    inner.initialize(false, &[]);
    inner.write("new.txt", "work of another repository");
}

pub(super) fn assert_refused(
    checkout: &Checkout,
    places: &[&str],
    stash: impl Fn() -> Result<(), GitError>,
) {
    let before = checkout.everything();
    let error = stash().unwrap_err();
    for place in places {
        assert!(
            error.context.contains(&format!("\"{place}\"")),
            "{}",
            error.context
        );
    }
    assert!(error.context.starts_with("Nothing was changed"));
    assert!(checkout.everything() == before, "{places:?}");
}

#[test]
fn a_stash_refuses_where_an_unsaved_file_is_in_the_place_of_a_saved_one() {
    for (tracked, inside) in [
        ("place", "place/x.log"),
        ("place", "place/repository"),
        ("place.log/a.txt", "place.log"),
        ("only-committed.log", "only-committed.log"),
    ] {
        let checkout = checkout(&[tracked, "a.txt"]);
        checkout.write("a.txt", "edited work");
        let first = checkout.root.join(tracked.split('/').next().unwrap());
        if tracked == inside {
            let repo = checkout.repo();
            let mut index = repo.index().unwrap();
            index.remove_path(Path::new(tracked)).unwrap();
            index.write().unwrap();
        } else if first.is_dir() {
            std::fs::remove_dir_all(&first).unwrap();
        } else {
            std::fs::remove_file(&first).unwrap();
        }
        if inside.ends_with("repository") {
            add_repository(&checkout, inside);
        } else {
            checkout.write(inside, "ignored work");
        }
        assert_refused(&checkout, &[tracked], || git_stash(checkout.path()));
        assert_refused(&checkout, &[tracked], || {
            stash_for_handoff(&checkout.path()).map(drop)
        });
    }
    // An untracked file is part of the stash of a hand off only.
    let checkout = checkout(&["place"]);
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    checkout.write("place/new.txt", "new work");
    let before = checkout.disk();
    assert_refused(&checkout, &["place"], || git_stash(checkout.path()));
    let stash = stash_for_handoff(&checkout.path()).unwrap().unwrap();
    apply_handoff_stash(&checkout.path(), &stash).unwrap();
    assert!(checkout.disk() == before);
}

#[test]
fn what_git_does_not_move_stays_in_its_folder() {
    let checkout = checkout(&["a.txt", "folder/b.txt"]);
    checkout.write("a.txt", "edited work");
    checkout.write("new/file.txt", "new work");
    checkout.write("new/deep/x.log", "ignored work");
    checkout.write("empty/after/new.txt", "new work");
    checkout.write("folder/x.log", "ignored work");
    add_repository(&checkout, "new/repository");
    add_repository(&checkout, "repository");
    let linked = checkout.root.join("new/linked");
    checkout.repo().worktree("linked", &linked, None).unwrap();
    checkout.write("new/linked/new.txt", "work of a linked worktree");

    symlink("folder", checkout.root.join("new-link")).unwrap();
    let before = (checkout.index(), checkout.disk());
    let mut expected = before.1.clone();
    expected.insert(b"one/two/a.txt".to_vec(), b"old".to_vec());
    expected.remove(&b"one/two/new/file.txt"[..]);
    expected.remove(&b"one/two/empty/after/new.txt"[..]);
    expected.remove(&b"one/two/new-link"[..]);
    let stash = stash_for_handoff(&checkout.path()).unwrap().unwrap();
    assert!(checkout.disk() == expected);
    assert!(!checkout.root.join("empty").exists());
    assert!(checkout.root.join("new/repository/.git/HEAD").exists());
    assert!(crate::git::has_no_changes_to_move(&checkout.path()).unwrap());
    apply_handoff_stash(&checkout.path(), &stash).unwrap();
    assert!((checkout.index(), checkout.disk()) == before);
}

#[test]
fn a_staged_file_and_the_folder_in_its_place_are_not_moved() {
    let checkout = checkout(&["a.txt"]);
    checkout.write("place", "staged work");
    git_stage(checkout.path(), None).unwrap();
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    checkout.write("place/new.txt", "new work");
    assert_refused(&checkout, &["place"], || {
        stash_for_handoff(&checkout.path()).map(drop)
    });
    // An empty folder holds nothing.
    std::fs::remove_file(checkout.root.join("place/new.txt")).unwrap();
    stash_for_handoff(&checkout.path()).unwrap().unwrap();
}

#[test]
fn a_link_in_the_place_of_a_folder_moves_with_its_target() {
    for target in ["new.txt", "new"] {
        let checkout = checkout(&["folder/a.txt"]);
        std::fs::remove_dir_all(checkout.root.join("folder")).unwrap();
        symlink(target, checkout.root.join("folder")).unwrap();
        git_stage(checkout.path(), None).unwrap();
        checkout.write("new.txt", "new work");
        checkout.write("new/file.txt", "new work");
        let before = checkout.disk();
        let stash = stash_for_handoff(&checkout.path()).unwrap().unwrap();
        assert_eq!(checkout.content("folder/a.txt").as_deref(), Some("old"));
        assert_eq!(checkout.content("new.txt"), None);
        apply_handoff_stash(&checkout.path(), &stash).unwrap();
        assert!(checkout.disk() == before);
    }
}

#[test]
fn an_edited_file_that_git_was_told_not_to_look_at_is_refused() {
    type Stash = fn(&Checkout) -> Result<(), GitError>;
    let stashes: [Stash; 2] = [
        |checkout| git_stash(checkout.path()),
        |checkout| stash_for_handoff(&checkout.path()).map(drop),
    ];
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        for stash in stashes {
            let checkout = checkout(&["a.txt", "config.txt", "left-out.txt"]);
            let tell = |flag: &str, name: &str| {
                git_in_dir(&checkout.root, &["update-index", flag, name]).unwrap();
            };
            tell(flag, "config.txt");
            tell("--skip-worktree", "left-out.txt");
            std::fs::remove_file(checkout.root.join("left-out.txt")).unwrap();
            checkout.write("a.txt", "edited work");
            checkout.write("config.txt", "local settings");
            assert_refused(&checkout, &["config.txt"], || stash(&checkout));
            let relocation = "4b2f0f6e-31f5-4b9c-9d7a-6a8f0f1c2d3e";
            assert_refused(&checkout, &["config.txt"], || {
                crate::git::stash_for_workspace_relocation(&checkout.path(), relocation).map(drop)
            });
            assert_refused(&checkout, &["config.txt"], || {
                crate::git::validate_handoff_changes(&checkout.path(), None)
            });

            // Without an edit it is a file like any other.
            checkout.write("config.txt", "old");
            stash(&checkout).unwrap();
            assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
            assert_eq!(checkout.content("config.txt").as_deref(), Some("old"));
        }
        // A move leaves the file out as before, and keeps what Git was told.
        let checkout = checkout(&["a.txt", "config.txt", "left-out.txt"]);
        for (flag, name) in [(flag, "config.txt"), ("--skip-worktree", "left-out.txt")] {
            git_in_dir(&checkout.root, &["update-index", flag, name]).unwrap();
        }
        std::fs::remove_file(checkout.root.join("left-out.txt")).unwrap();
        checkout.write("a.txt", "edited work");
        let flags = || git_in_dir(&checkout.root, &["ls-files", "-v"]).unwrap();
        let before = flags();
        stash_for_handoff(&checkout.path()).unwrap().unwrap();
        assert_eq!(checkout.content("left-out.txt"), None);
        assert_eq!(flags(), before);
        assert!(crate::git::has_no_changes_to_move(&checkout.path()).unwrap());
    }
}

#[test]
fn a_pop_does_not_pass_over_a_file_that_git_was_told_not_to_look_at() {
    for flag in ["--skip-worktree", "--assume-unchanged"] {
        for local in [Some("local settings"), Some("old"), None] {
            let checkout = checkout(&["a.txt", "config.txt"]);
            checkout.write("a.txt", "stashed");
            checkout.write("config.txt", "stashed");
            git_stash(checkout.path()).unwrap();
            let tell = |flag: &str| {
                git_in_dir(&checkout.root, &["update-index", flag, "config.txt"]).unwrap();
            };
            tell(flag);
            match local {
                Some(content) => checkout.write("config.txt", content),
                None => std::fs::remove_file(checkout.root.join("config.txt")).unwrap(),
            }
            assert_refused(&checkout, &["config.txt"], || {
                git_stash_pop(checkout.path(), 0, None)
            });
            assert_refused(&checkout, &["config.txt"], || stash_pop(&checkout.path()));
            tell("--no-skip-worktree");
            tell("--no-assume-unchanged");
            checkout.write("config.txt", "old");
            git_stash_pop(checkout.path(), 0, None).unwrap();
            assert_eq!(checkout.content("config.txt").as_deref(), Some("stashed"));
        }
    }
}

#[test]
fn a_submodule_that_was_taken_out_of_the_index_is_refused() {
    let checkout = checkout(&["a.txt"]);
    let child = add_submodule(&checkout, "sub");
    child.write("new.txt", "work in the submodule");
    checkout.write("a.txt", "edited work");
    git_in_dir(&checkout.root, &["rm", "-q", "--cached", "sub"]).unwrap();
    assert_refused(&checkout, &["sub"], || git_stash(checkout.path()));
    assert_refused(&checkout, &["sub"], || {
        stash_for_handoff(&checkout.path()).map(drop)
    });
    // Without its folder there is nothing to keep.
    let moved = checkout.outer.path().join("moved");
    std::fs::rename(checkout.root.join("sub"), moved).unwrap();
    stash_for_handoff(&checkout.path()).unwrap().unwrap();
    assert!(crate::git::has_no_changes_to_move(&checkout.path()).unwrap());
}

#[test]
fn a_stash_keeps_what_is_in_the_place_of_a_submodule() {
    for (name, place) in [
        ("sub", "sub"),
        ("deps/sub", "deps/sub"),
        ("deps/sub", "deps"),
    ] {
        for flag in ["", "--skip-worktree", "--assume-unchanged", "removed"] {
            for is_link in [false, true] {
                let checkout = checkout(&["a.txt"]);
                add_submodule(&checkout, name);
                checkout.write("a.txt", "edited work");
                let git = |arguments: &[&str]| git_in_dir(&checkout.root, arguments).unwrap();
                match flag {
                    "" => {}
                    "removed" => drop(git(&["rm", "-q", "--cached", name])),
                    flag => drop(git(&["update-index", flag, name])),
                }
                let path = checkout.root.join(place);
                std::fs::remove_dir_all(&path).unwrap();
                match is_link {
                    true => symlink("keep.txt", &path).unwrap(),
                    false => std::fs::write(&path, "new work").unwrap(),
                }
                assert_refused(&checkout, &[name], || git_stash(checkout.path()));
                assert!(git_list_stashes(checkout.path()).unwrap().is_empty());

                std::fs::rename(&path, checkout.outer.path().join("moved")).unwrap();
                git_stash(checkout.path()).unwrap();
                assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
            }
        }
    }
    // Its own files do not stop a stash, and neither does another folder there.
    for is_own in [true, false] {
        let checkout = checkout(&["a.txt"]);
        add_submodule(&checkout, "deps/sub");
        if !is_own {
            std::fs::remove_dir_all(checkout.root.join("deps/sub")).unwrap();
        }
        checkout.write("deps/sub/new.txt", "new work");
        checkout.write("a.txt", "edited work");
        let mut before = checkout.disk();
        git_stash(checkout.path()).unwrap();
        before.insert(b"one/two/a.txt".to_vec(), b"old".to_vec());
        assert!(checkout.disk() == before);
    }
}

#[test]
fn a_pop_refuses_where_it_would_replace_an_unsaved_file() {
    for (stashed, unsaved) in [
        ("n.log", "n.log"),
        ("folder.log/f.txt", "folder.log"),
        ("place", "place/x.log"),
        ("new.txt", "new.txt"),
    ] {
        let checkout = checkout(&["a.txt"]);
        checkout.write(stashed, "stashed");
        checkout.write("a.txt", "stashed too");
        let repo = checkout.repo();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new(stashed)).unwrap();
        index.write().unwrap();
        let stash = stash_for_handoff(&checkout.path()).unwrap().unwrap();
        checkout.write(unsaved, "later work");
        assert_refused(&checkout, &[stashed], || {
            git_stash_pop(checkout.path(), 0, None)
        });
        assert_refused(&checkout, &[stashed], || stash_pop(&checkout.path()));
        assert_refused(&checkout, &[stashed], || {
            apply_handoff_stash(&checkout.path(), &stash)
        });
        let first = checkout.root.join(unsaved.split('/').next().unwrap());
        std::fs::rename(first, checkout.outer.path().join("moved")).unwrap();
        git_stash_pop(checkout.path(), 0, None).unwrap();
        assert_eq!(checkout.content(stashed).as_deref(), Some("stashed"));
        assert!(git_list_stashes(checkout.path()).unwrap().is_empty());
    }
}

#[test]
fn an_ordinary_stash_and_pop_work_as_before() {
    let checkout = checkout(&["a.txt", "gone.txt", "folder/b.txt", "folder/c.txt"]);
    let child = add_submodule(&checkout, "sub");
    child.write("x.log", "work in the submodule");
    child.write("keep.txt", "next");
    child.commit_all();
    checkout.write("a.txt", "edited");
    checkout.write("folder/b.txt", "staged");
    checkout.write("added.txt", "staged");
    for name in ["folder/b.txt", "added.txt"] {
        git_stage(checkout.path(), Some(name.to_string())).unwrap();
    }
    std::fs::remove_file(checkout.root.join("gone.txt")).unwrap();
    checkout.write("folder/x.log", "ignored work");
    checkout.write("folder/new.txt", "new work");
    add_repository(&checkout, "repository");
    let before = checkout.disk();

    git_stash(checkout.path()).unwrap();
    assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
    assert_eq!(checkout.content("added.txt"), None);
    for name in [
        "folder/x.log",
        "folder/new.txt",
        "repository/new.txt",
        "sub/x.log",
    ] {
        assert!(checkout.content(name).is_some(), "{name}");
    }
    git_stash_pop(checkout.path(), 0, None).unwrap();
    assert!(checkout.disk() == before);
}

#[test]
fn a_stash_and_a_pop_leave_other_names_and_files_behind_links_alone() {
    type Stash = fn(&Checkout) -> Result<(), GitError>;
    let stashes: [Stash; 2] = [
        |checkout| git_stash(checkout.path()),
        |checkout| stash_for_handoff(&checkout.path()).map(drop),
    ];
    for stash in stashes {
        for target in ["../outside.txt", "x.log", "missing.txt"] {
            let checkout = checkout(&["a.txt", "b.txt"]);
            checkout.write("x.log", "ignored work");
            checkout.write("b.txt", "edited work");
            let place = checkout.root.join("a.txt");
            std::fs::remove_file(&place).unwrap();
            symlink(target, &place).unwrap();
            assert_refused(&checkout, &["a.txt"], || stash(&checkout));
        }

        let checkout = checkout(&["a.txt", "b.txt"]);
        let (place, other) = (
            checkout.root.join("a.txt"),
            checkout.root.join("../same.txt"),
        );
        checkout.write("a.txt", "edited work");
        std::fs::hard_link(&place, &other).unwrap();
        stash(&checkout).unwrap();
        assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
        assert_eq!(
            checkout.content("../same.txt").as_deref(),
            Some("edited work")
        );
        std::fs::remove_file(&other).unwrap();
        std::fs::hard_link(&place, &other).unwrap();
        git_stash_pop(checkout.path(), 0, None).unwrap();
        assert_eq!(checkout.content("a.txt").as_deref(), Some("edited work"));
        assert_eq!(checkout.content("../same.txt").as_deref(), Some("old"));
    }

    // A tracked link is a file of its own.
    let checkout = checkout(&["a.txt", "b.txt"]);
    let link = checkout.root.join("link");
    symlink("a.txt", &link).unwrap();
    checkout.commit_all();
    std::fs::remove_file(&link).unwrap();
    symlink("../outside.txt", &link).unwrap();
    let before = checkout.disk();
    git_stash(checkout.path()).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("a.txt"));
    git_stash_pop(checkout.path(), 0, None).unwrap();
    assert!(checkout.disk() == before);
}

#[test]
fn a_stash_that_stopped_after_it_was_saved_says_so() {
    let checkout = checkout(&["folder/a.txt", "b.txt"]);
    checkout.write("b.txt", "edited work");
    std::fs::remove_file(checkout.root.join("folder/a.txt")).unwrap();
    with_locked_folder(&checkout, "folder", || {
        let error = git_stash(checkout.path()).unwrap_err();
        let start = "The changes were saved as the newest stash";
        assert!(error.context.starts_with(start), "{}", error.context);
        assert_eq!(git_list_stashes(checkout.path()).unwrap().len(), 1);
    });
}
