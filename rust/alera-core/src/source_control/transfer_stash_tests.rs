//! Other programs write while changes move to another checkout. Whatever they
//! write stays, and a move that is refused leaves everything as it was. The
//! writes happen at fixed points of the move.

use std::io::Write;
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};
use std::panic::{catch_unwind, AssertUnwindSafe};

use super::super::action_scope_recovery_tests::with_locked_folder;
use super::super::action_scope_tests::Checkout;
use super::super::discard_plan_random_tests::{contents_of, copy, on_disk, Contents};
use super::*;
use crate::git::{
    apply_handoff_stash, find_workspace_relocation_snapshot, has_no_changes_to_move,
    stash_for_handoff, stash_for_workspace_relocation,
};

#[path = "transfer_stash_random_tests.rs"]
mod random_tests;
#[path = "transfer_stash_recovery_tests.rs"]
mod recovery_tests;

const RELOCATION: &str = "4b2f0f6e-31f5-4b9c-9d7a-6a8f0f1c2d3e";

fn at(point: During, write: impl Fn() + 'static) {
    OTHER_PROGRAM.set(Some(Box::new(move |reached| {
        if reached == point {
            write();
        }
    })));
}

fn no_one_writes() {
    OTHER_PROGRAM.set(None);
}

/// Every kind of change: edited, clean, gone, new and staged files.
fn changed_checkout() -> Checkout {
    let checkout = Checkout::new(
        false,
        &["a.txt", "b.txt", "clean.txt", "gone.txt", "d/x.txt"],
    );
    checkout.write("staged.txt", "staged work");
    checkout.write("b.txt", "staged work");
    git_stage(checkout.path(), None).unwrap();
    checkout.write("b.txt", "edited work");
    checkout.write("a.txt", "edited work");
    checkout.write("new/file.txt", "new work");
    std::fs::remove_file(checkout.root.join("gone.txt")).unwrap();
    checkout
}

fn listed(checkout: &Checkout) -> Vec<String> {
    let stashes = git_list_stashes(checkout.path()).unwrap();
    stashes.into_iter().map(|stash| stash.oid).collect()
}

fn folders_aside(checkout: &Checkout) -> Vec<PathBuf> {
    std::fs::read_dir(checkout.repo().path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("alera-"))
        .collect()
}

fn saved_contents(checkout: &Checkout, stash: &str) -> Contents {
    let repo = checkout.repo();
    let stash = repo.find_commit(Oid::from_str(stash).unwrap()).unwrap();
    let mut saved = Contents::new();
    for commit in [Some(stash.clone()), stash.parent(2).ok()]
        .into_iter()
        .flatten()
    {
        let mut index = Index::new().unwrap();
        index.read_tree(&commit.tree().unwrap()).unwrap();
        saved.extend(contents_of(&repo, &index));
    }
    saved
}

type Move = fn(&Checkout) -> Result<Option<String>, GitError>;
const MOVES: [Move; 2] = [
    |checkout| stash_for_handoff(&checkout.path()),
    |checkout| stash_for_workspace_relocation(&checkout.path(), RELOCATION),
];

#[test]
fn a_file_that_changes_during_the_move_keeps_its_content() {
    type Write = fn(&Path);
    let writes: [(&str, Write); 9] = [
        ("a.txt", |root| {
            std::fs::write(root.join("a.txt"), "later work").unwrap()
        }),
        ("b.txt", |root| {
            std::fs::write(root.join("b.txt"), "later work").unwrap()
        }),
        ("clean.txt", |root| {
            std::fs::write(root.join("clean.txt"), "later work").unwrap()
        }),
        ("staged.txt", |root| {
            std::fs::write(root.join("staged.txt"), "later work").unwrap()
        }),
        ("gone.txt", |root| {
            std::fs::write(root.join("gone.txt"), "later work").unwrap()
        }),
        ("new/file.txt", |root| {
            std::fs::write(root.join("new/file.txt"), "later work").unwrap()
        }),
        ("a.txt", |root| {
            let mode = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(root.join("a.txt"), mode).unwrap();
        }),
        ("a.txt", |root| {
            std::fs::remove_file(root.join("a.txt")).unwrap();
            symlink("clean.txt", root.join("a.txt")).unwrap();
        }),
        ("new/file.txt", |root| {
            std::fs::remove_file(root.join("new/file.txt")).unwrap()
        }),
    ];
    for (number, (name, write)) in writes.into_iter().enumerate() {
        for point in [During::Saved, During::Compared] {
            // Between the two comparisons only the files that move are looked at.
            if point == During::Compared && ["clean.txt", "gone.txt"].contains(&name) {
                continue;
            }
            for take in MOVES {
                let checkout = changed_checkout();
                let expected = copy(&checkout);
                write(&expected.root);
                let root = checkout.root.clone();
                at(point, move || write(&root));
                let result = take(&checkout);
                no_one_writes();
                let label = format!("{number} {name} {point:?}");
                let mode = |checkout: &Checkout| {
                    let metadata = checkout.root.join("a.txt").symlink_metadata();
                    metadata.unwrap().mode()
                };
                assert_eq!(on_disk(&checkout), on_disk(&expected), "{label}");
                assert_eq!(mode(&checkout), mode(&expected), "{label}");
                assert!(checkout.index() == expected.index(), "{label}");
                let error = result.unwrap_err();
                assert!(
                    error.context.starts_with("Nothing was moved"),
                    "{}",
                    error.context
                );
                assert!(error.context.contains(name), "{label} {}", error.context);
                // The next try starts from what is there now.
                assert!(listed(&checkout).is_empty(), "{label}");
                assert!(folders_aside(&checkout).is_empty(), "{label}");
                let found = find_workspace_relocation_snapshot(&checkout.path(), RELOCATION);
                assert_eq!(found.unwrap(), None, "{label}");
                if checkout.root.join("a.txt").is_symlink() {
                    // Refused on its own: a link in the place of a committed file.
                    continue;
                }
                let stash = take(&checkout).unwrap().unwrap();
                assert!(has_no_changes_to_move(&checkout.path()).unwrap(), "{label}");
                apply_handoff_stash(&checkout.path(), &stash).unwrap();
                assert_eq!(on_disk(&checkout), on_disk(&expected), "{label}");
            }
        }
    }
}

#[test]
fn a_file_written_after_its_turn_stays_where_it_is() {
    for take in MOVES {
        let checkout = changed_checkout();
        let before = on_disk(&checkout);
        let root = checkout.root.clone();
        at(During::Swapped, move || {
            std::fs::create_dir_all(root.join("new")).unwrap();
            for name in ["a.txt", "gone.txt", "clean.txt", "new/file.txt"] {
                std::fs::write(root.join(name), "later work").unwrap();
            }
        });
        let stash = take(&checkout).unwrap().unwrap();
        no_one_writes();
        for name in ["a.txt", "gone.txt", "clean.txt", "new/file.txt"] {
            assert_eq!(
                checkout.content(name).as_deref(),
                Some("later work"),
                "{name}"
            );
        }
        let saved = saved_contents(&checkout, &stash);
        for name in ["a.txt", "b.txt", "staged.txt", "new/file.txt"] {
            assert_eq!(saved[name], before[name], "{name}");
        }
        assert!(folders_aside(&checkout).is_empty());
    }
}

#[test]
fn what_cannot_go_back_is_kept_and_named() {
    for take in MOVES {
        let checkout = changed_checkout();
        let mut open = std::fs::File::options()
            .append(true)
            .open(checkout.root.join("b.txt"))
            .unwrap();
        let root = checkout.root.clone();
        let written = std::cell::RefCell::new(move || {
            open.write_all(b" and more").unwrap();
            std::fs::write(root.join("a.txt"), "later work").unwrap();
        });
        at(During::Swapped, move || (*written.borrow_mut())());
        let error = take(&checkout).unwrap_err();
        no_one_writes();
        assert_eq!(checkout.content("a.txt").as_deref(), Some("later work"));
        assert_eq!(
            checkout.content("b.txt").as_deref(),
            Some("edited work and more")
        );
        assert_eq!(
            checkout.content("staged.txt").as_deref(),
            Some("staged work")
        );
        assert_eq!(
            checkout.content("new/file.txt").as_deref(),
            Some("new work")
        );
        assert_eq!(checkout.content("gone.txt"), None);
        let stashes = listed(&checkout);
        let [stash] = &stashes[..] else {
            panic!("{}", error.context);
        };
        let folders = folders_aside(&checkout);
        let [folder] = &folders[..] else {
            panic!("{}", error.context);
        };
        for part in [stash, folder.to_str().unwrap(), "\"a.txt\""] {
            assert!(error.context.contains(part), "{part} {}", error.context);
        }
        let kept = std::fs::read_to_string(folder.join("taken/a.txt")).unwrap();
        assert_eq!(kept, "edited work");
    }
}

#[test]
fn a_move_that_fails_puts_everything_back() {
    for take in MOVES {
        let checkout = changed_checkout();
        // The last file of the move is in the folder that cannot change.
        checkout.write("z/locked.txt", "new work");
        // An empty folder is in the place of a deleted file.
        let empty = checkout.root.join("gone.txt/inside");
        std::fs::create_dir_all(&empty).unwrap();
        let before = (checkout.index(), checkout.disk());
        with_locked_folder(&checkout, "z", || {
            let error = take(&checkout).unwrap_err();
            assert!(
                error.context.contains("\"z/locked.txt\""),
                "{}",
                error.context
            );
        });
        assert!((checkout.index(), checkout.disk()) == before);
        assert!(listed(&checkout).is_empty() && folders_aside(&checkout).is_empty());
        assert!(empty.is_dir());
        take(&checkout).unwrap().unwrap();
        assert_eq!(checkout.content("gone.txt").as_deref(), Some("old"));
        assert!(has_no_changes_to_move(&checkout.path()).unwrap());
    }
}

#[test]
fn only_the_stash_of_this_move_goes_away() {
    for take in MOVES {
        let checkout = changed_checkout();
        let add = |checkout: &Path, text: &str| {
            let mut repo = Repository::open(checkout).unwrap();
            let keep = Some(git2::StashFlags::KEEP_ALL);
            let signature = Signature::now("Test", "test@example.com").unwrap();
            repo.stash_save(&signature, text, keep).unwrap();
        };
        add(&checkout.root, "older");
        let root = checkout.root.clone();
        at(During::Saved, move || {
            std::fs::write(root.join("a.txt"), "later work").unwrap();
            add(&root, "newer");
        });
        take(&checkout).unwrap_err();
        no_one_writes();
        let stashes = git_list_stashes(checkout.path()).unwrap();
        let messages = stashes
            .iter()
            .map(|it| it.message.as_str())
            .collect::<Vec<_>>();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].ends_with("newer") && messages[1].ends_with("older"));
        let newest = checkout
            .repo()
            .find_reference("refs/stash")
            .unwrap()
            .target();
        assert_eq!(newest.unwrap().to_string(), stashes[0].oid);
        crate::git_cli::git_in_dir(&checkout.root, &["stash", "drop", "stash@{1}"]).unwrap();
        crate::git_cli::git_in_dir(&checkout.root, &["stash", "drop"]).unwrap();
    }
}

#[test]
fn a_move_that_stopped_goes_on() {
    let relocate = MOVES[1];
    for point in [
        During::Saved,
        During::Compared,
        During::Swapped,
        During::Indexed,
    ] {
        for later in [None, Some("a.txt"), Some("clean.txt"), Some("new/file.txt")] {
            let checkout = changed_checkout();
            let done = copy(&checkout);
            relocate(&done).unwrap().unwrap();
            let before = on_disk(&checkout);
            at(point, || panic!("the process stops here"));
            catch_unwind(AssertUnwindSafe(|| relocate(&checkout))).unwrap_err();
            no_one_writes();
            let stashes = listed(&checkout);
            let [stash] = &stashes[..] else {
                panic!("{point:?}")
            };
            let saved = saved_contents(&checkout, stash);
            for name in ["a.txt", "b.txt", "staged.txt", "new/file.txt"] {
                assert_eq!(saved[name], before[name], "{point:?} {name}");
            }
            let Some(name) = later else {
                let result = relocate(&checkout).unwrap();
                assert_eq!(result.as_ref(), Some(stash), "{point:?}");
                assert_eq!(on_disk(&checkout), on_disk(&done), "{point:?}");
                assert!(checkout.index() == done.index());
                assert!(folders_aside(&checkout).is_empty());
                continue;
            };
            // Only files that are what the stash holds are taken.
            checkout.write(name, "later work");
            let before = (checkout.index(), checkout.disk());
            let error = relocate(&checkout).unwrap_err();
            for part in [name, stash] {
                assert!(error.context.contains(part), "{point:?} {}", error.context);
            }
            assert!((checkout.index(), checkout.disk()) == before, "{point:?}");
            assert_eq!(&listed(&checkout)[..], std::slice::from_ref(stash));
            let found = find_workspace_relocation_snapshot(&checkout.path(), RELOCATION);
            assert_eq!(found.unwrap().as_ref(), Some(stash));
        }
    }
}

#[test]
fn a_move_that_stopped_while_it_put_files_back_loses_nothing() {
    let mut finished = false;
    for steps in 0.. {
        let checkout = changed_checkout();
        let before = on_disk(&checkout);
        let root = checkout.root.clone();
        let open = std::fs::File::options()
            .append(true)
            .open(root.join("new/file.txt"))
            .unwrap();
        let left = std::cell::Cell::new(steps);
        OTHER_PROGRAM.set(Some(Box::new(move |point| match point {
            During::Swapped => {
                (&open).write_all(b" and more").unwrap();
                for name in ["a.txt", "gone.txt"] {
                    std::fs::write(root.join(name), "later work").unwrap();
                }
            }
            During::PuttingBack if left.get() == 0 => panic!("the process stops here"),
            During::PuttingBack => left.set(left.get() - 1),
            _ => {}
        })));
        let result = catch_unwind(AssertUnwindSafe(|| MOVES[1](&checkout)));
        no_one_writes();
        // The next try may refuse, and still every content is somewhere.
        let next = MOVES[1](&checkout);
        let stashes = listed(&checkout);
        let mut places = vec![checkout.everything()];
        places.extend(stashes.iter().map(|stash| {
            let saved = saved_contents(&checkout, stash).into_iter();
            saved
                .map(|(name, content)| (name.into_bytes(), content))
                .collect()
        }));
        let mut contents = before.into_values().collect::<Vec<_>>();
        contents.extend([b"later work".to_vec(), b"new work and more".to_vec()]);
        for content in contents {
            let is_there = places.iter().any(|it| it.values().any(|it| *it == content));
            let text = String::from_utf8_lossy(&content).into_owned();
            assert!(is_there, "{steps} {text:?} {next:?}");
        }
        let error = next.unwrap_err();
        assert!(
            error.context.contains(&stashes[0]),
            "{steps} {}",
            error.context
        );
        if result.is_ok() {
            finished = true;
            break;
        }
    }
    assert!(finished);
}

#[test]
fn a_checkout_on_another_disk_moves_too() {
    let checkout = changed_checkout();
    let Ok(other) = tempfile::tempdir_in("/dev/shm") else {
        return;
    };
    let device = |path: &Path| path.metadata().unwrap().dev();
    if device(other.path()) == device(&checkout.root) {
        return;
    }
    let root = other.path().canonicalize().unwrap().join("linked");
    checkout.repo().worktree("linked", &root, None).unwrap();
    let linked = Checkout { outer: other, root };
    linked.write("a.txt", "edited work");
    linked.write("new/run.sh", "new work");
    let mode = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(linked.root.join("new/run.sh"), mode).unwrap();
    symlink("a.txt", linked.root.join("link")).unwrap();
    let before = linked.disk();
    let root = linked.root.clone();
    at(During::Compared, move || {
        std::fs::write(root.join("a.txt"), "later work").unwrap();
    });
    stash_for_handoff(&linked.path()).unwrap_err();
    no_one_writes();
    assert_eq!(linked.content("a.txt").as_deref(), Some("later work"));
    linked.write("a.txt", "edited work");
    assert!(linked.disk() == before);

    let stash = stash_for_handoff(&linked.path()).unwrap().unwrap();
    assert!(has_no_changes_to_move(&linked.path()).unwrap());
    assert!(!linked.root.join("new").exists());
    apply_handoff_stash(&linked.path(), &stash).unwrap();
    assert!(linked.disk() == before);
}

#[test]
fn committed_files_come_back_with_their_own_line_endings() {
    for (committed, edited) in [
        ("*.txt text eol=crlf\n", "\n"),
        ("\n", "*.txt text eol=crlf\n"),
    ] {
        let checkout = Checkout::new(false, &[]);
        checkout.write(".gitattributes", committed);
        checkout.write("folder/a.txt", "one\ntwo\n");
        checkout.write("b.txt", "one\ntwo\n");
        checkout.commit_all();
        crate::git_cli::git_in_dir(&checkout.root, &["rm", "-qr", "--cached", "."]).unwrap();
        crate::git_cli::git_in_dir(&checkout.root, &["reset", "-q", "--hard"]).unwrap();
        checkout.write(".gitattributes", edited);
        checkout.write("folder/a.txt", "one\ntwo\nthree\n");
        std::fs::remove_file(checkout.root.join("b.txt")).unwrap();
        let other = copy(&checkout);
        crate::git_cli::git_in_dir(&other.root, &["stash", "push", "-q", "-u"]).unwrap();
        stash_for_handoff(&checkout.path()).unwrap().unwrap();
        assert_eq!(on_disk(&checkout), on_disk(&other), "{committed:?}");
    }
}

#[test]
fn a_sparse_checkout_moves_and_stays_sparse() {
    for take in MOVES {
        let checkout = Checkout::new(false, &["a.txt", "out/b.txt", "out/c.txt"]);
        let git =
            |arguments: &[&str]| crate::git_cli::git_in_dir(&checkout.root, arguments).unwrap();
        git(&[
            "sparse-checkout",
            "set",
            "--no-cone",
            "/a.txt",
            "/keep.txt",
            "/new/",
        ]);
        assert_eq!(checkout.content("out/b.txt"), None);
        checkout.write("a.txt", "edited work");
        checkout.write("new/file.txt", "new work");
        let before = checkout.disk();
        let stash = take(&checkout).unwrap().unwrap();
        assert!(has_no_changes_to_move(&checkout.path()).unwrap());
        crate::git::validate_handoff_removal(&checkout.path()).unwrap();
        assert_eq!(checkout.content("out/b.txt"), None);
        assert_eq!(git(&["status", "--porcelain"]), "");
        // The files that are left out are not part of the changes.
        assert_eq!(saved_contents(&checkout, &stash)["out/b.txt"], b"old");
        apply_handoff_stash(&checkout.path(), &stash).unwrap();
        assert!(checkout.disk() == before);
    }
}
