//! An action that ends in an error costs nobody a file, and another repository
//! inside the workspace is never part of an action.

use std::os::unix::fs::PermissionsExt;

use super::action_scope_tests::{some, Checkout};
use super::*;

/// Every form of discard that reaches [name], from the row to the whole
/// workspace.
fn every_discard(
    checkout: &Checkout,
    name: &str,
    area: GitChangeArea,
) -> Vec<Result<(), GitError>> {
    let folder = name.split('/').next().unwrap();
    [some(name), some(folder), None]
        .into_iter()
        .flat_map(|text| {
            [
                git_discard(checkout.path(), text.clone()),
                git_discard_area(checkout.path(), area, text),
            ]
        })
        .collect()
}

#[test]
fn a_locked_index_refuses_before_any_change() {
    let content = "one\ntwo\nthree\nfour\nfive\n";
    let checkout = Checkout::new(false, &["src/a.txt", "place"]);
    checkout.write("src/moved.txt", content);
    checkout.commit_all();
    checkout.write("src/a.txt", "edited work");
    checkout.write("src/new.txt", "new work");
    std::fs::rename(
        checkout.root.join("src/moved.txt"),
        checkout.root.join("src/renamed.txt"),
    )
    .unwrap();
    std::fs::remove_file(checkout.root.join("place")).unwrap();
    checkout.write("place/new.txt", "new work");

    let lock = checkout.root.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    let before = checkout.everything();
    for name in ["src/a.txt", "src/new.txt", "src/renamed.txt"] {
        for area in [GitChangeArea::Unstaged, GitChangeArea::Untracked] {
            for (step, result) in every_discard(&checkout, name, area).iter().enumerate() {
                // A section can have nothing to do for one file.
                assert!(result.is_err() || step == 1, "{name} {area:?} {step}");
                assert!(checkout.everything() == before, "{name} {area:?} {step}");
            }
        }
    }
    let error = git_discard(checkout.path(), None).unwrap_err();
    assert!(error.context.contains("index.lock"), "{}", error.context);

    std::fs::remove_file(lock).unwrap();
    git_discard(checkout.path(), None).unwrap();
    assert!(git_status(checkout.path()).unwrap().entries.is_empty());
    assert_eq!(checkout.content("place").as_deref(), Some("old"));
    assert_eq!(checkout.content("src/moved.txt").as_deref(), Some(content));
    assert_nothing_is_kept_aside(&checkout);
}

#[test]
fn a_linked_worktree_looks_at_its_own_lock() {
    let main = Checkout::new(false, &["a.txt"]);
    let linked = Checkout::new(false, &[]);
    let root = linked.outer.path().join("one/linked");
    main.repo().worktree("linked", &root, None).unwrap();
    let linked = Checkout {
        root,
        outer: linked.outer,
    };
    linked.write("a.txt", "edited work");
    linked.write("new.txt", "new work");
    let lock = linked.repo().path().join("index.lock");
    std::fs::write(&lock, "").unwrap();
    let before = linked.disk();
    git_discard(linked.path(), None).unwrap_err();
    assert!(linked.disk() == before);

    std::fs::rename(lock, main.root.join(".git/index.lock")).unwrap();
    git_discard(linked.path(), None).unwrap();
    assert_eq!(linked.content("a.txt").as_deref(), Some("old"));
    assert_eq!(linked.content("new.txt"), None);
}

#[test]
fn a_locked_submodule_refuses_before_any_change() {
    let checkout = Checkout::new(false, &["a.txt"]);
    let child = add_submodule(&checkout, "sub");
    child.write("keep.txt", "next");
    let next = child.commit_all();
    checkout.write("a.txt", "edited work");
    checkout.write("new.txt", "new work");
    std::fs::write(child.root.join(".git/index.lock"), "").unwrap();
    let before = checkout.everything();
    git_discard(checkout.path(), None).unwrap_err();
    assert!(checkout.everything() == before);
    assert_eq!(child.repo().head().unwrap().target(), Some(next));
}

/// Runs [test] with a folder that takes no new files, or not at all for a user
/// that no permission stops.
pub(super) fn with_locked_folder(checkout: &Checkout, folder: &str, test: impl FnOnce()) {
    struct Locked(PathBuf);
    impl Locked {
        fn set_mode(&self, mode: u32) {
            std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    }
    impl Drop for Locked {
        fn drop(&mut self) {
            self.set_mode(0o755);
        }
    }
    let locked = Locked(checkout.root.join(folder));
    locked.set_mode(0o555);
    if std::fs::write(locked.0.join("probe"), "").is_err() {
        test();
    }
}

#[test]
fn a_checkout_that_fails_removes_no_file() {
    // The folder that fails comes before or after the place that is needed.
    for folder in ["a-locked", "z-locked"] {
        for in_the_way in [
            None,
            Some(("place", "place/new.txt")),
            Some(("place/old.txt", "place")),
        ] {
            let tracked = format!("{folder}/gone.txt");
            let mut names = vec![tracked.as_str(), "b.txt"];
            names.extend(in_the_way.map(|(name, _)| name));
            let checkout = Checkout::new(false, &names);
            std::fs::remove_file(checkout.root.join(&tracked)).unwrap();
            checkout.write("new.txt", "new work");
            if let Some((name, new)) = in_the_way {
                std::fs::remove_file(checkout.root.join(name)).unwrap();
                let _ = std::fs::remove_dir(checkout.root.join("place"));
                checkout.write(new, "work in the way");
            }
            let before = checkout.disk();
            with_locked_folder(&checkout, folder, || {
                let error = git_discard(checkout.path(), None).unwrap_err();
                let label = format!("{folder} {in_the_way:?} {}", error.context);
                assert_eq!(checkout.content("new.txt").as_deref(), Some("new work"));
                let Some((_, new)) = in_the_way else {
                    assert!(checkout.disk() == before, "{label}");
                    return;
                };
                if checkout.disk() == before {
                    assert_nothing_is_kept_aside(&checkout);
                    return;
                }
                // Its place is taken by the restored file, so the error says
                // where it is.
                let kept = kept_aside(&checkout);
                assert_eq!(kept.len(), 1, "{label}");
                let content = std::fs::read_to_string(kept[0].join(new)).unwrap();
                assert_eq!(content, "work in the way", "{label}");
                assert!(error.context.contains(kept[0].to_str().unwrap()), "{label}");
            });
        }
    }
}

#[test]
fn a_file_that_cannot_be_removed_is_named() {
    let checkout = Checkout::new(false, &["a.txt", "locked/b.txt"]);
    checkout.write("a.txt", "edited");
    checkout.write("locked/new.txt", "new work");
    checkout.write("new.txt", "new");
    with_locked_folder(&checkout, "locked", || {
        let error = git_discard(checkout.path(), None).unwrap_err();
        assert!(error.context.contains("\"locked/new.txt\""));
        assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
        assert_eq!(checkout.content("new.txt"), None);
        assert!(checkout.content("locked/new.txt").is_some());
    });
}

#[test]
fn a_repository_inside_the_workspace_is_never_removed() {
    for (kind, name) in [
        ("clone", "area/inner"),
        ("worktree", "area/inner"),
        ("clone", "inner"),
        ("worktree", "inner"),
    ] {
        let checkout = Checkout::new(false, &["a.txt"]);
        let root = checkout.root.join(name);
        std::fs::create_dir_all(root.parent().unwrap()).unwrap();
        if kind == "clone" {
            let inner = Checkout {
                outer: tempfile::tempdir().unwrap(),
                root: root.clone(),
            };
            std::fs::create_dir(&root).unwrap();
            inner.initialize(false, &["work.txt"]);
        } else {
            checkout.repo().worktree("inner", &root, None).unwrap();
        }
        std::fs::write(root.join("work.txt"), "edited work").unwrap();
        std::fs::write(root.join("new.txt"), "new work").unwrap();
        checkout.write("a.txt", "edited");
        checkout.write("area/new.txt", "new");
        let before = checkout.everything();

        let area = GitChangeArea::Untracked;
        let folder = name.split('/').next().unwrap();
        for text in [name, folder] {
            for result in [
                git_discard(checkout.path(), some(text)),
                git_discard_area(checkout.path(), area, some(text)),
            ] {
                let error = result.unwrap_err();
                assert!(error.context.contains(&format!("\"{name}\"")), "{text}");
                assert!(error.context.ends_with("Nothing was changed."));
                assert!(checkout.everything() == before, "{kind} {name} {text}");
            }
        }

        // A whole section or everything goes on with the rest and names it.
        let mut expected = before;
        for (step, gone) in [(0, "area/new.txt"), (1, "a.txt")] {
            let error = match step {
                0 => git_discard_area(checkout.path(), area, None),
                _ => git_discard(checkout.path(), None),
            }
            .unwrap_err();
            assert!(error.context.contains(&format!("\"{name}\"")));
            assert!(error.context.ends_with("The other changes were handled."));
            let key = [b"one/two/", gone.as_bytes()].concat();
            if step == 0 {
                expected.remove(&key);
            } else {
                expected.insert(key, b"old".to_vec());
                let index = b"one/two/.git/index".to_vec();
                expected.insert(index.clone(), checkout.everything()[&index].clone());
            }
            assert!(checkout.everything() == expected, "{kind} {name} {step}");
        }
    }
}

pub(super) fn add_submodule(checkout: &Checkout, name: &str) -> Checkout {
    let child = Checkout {
        outer: tempfile::tempdir().unwrap(),
        root: checkout.root.join(name),
    };
    std::fs::create_dir_all(&child.root).unwrap();
    child.initialize(false, &[]);
    let modules = format!("[submodule \"{name}\"]\n\tpath = {name}\n\turl = ./{name}\n");
    checkout.write(".gitmodules", &modules);
    let repo = checkout.repo();
    let mut index = repo.index().unwrap();
    for path in [name, ".gitmodules"] {
        index.add_path(Path::new(path)).unwrap();
    }
    index.write().unwrap();
    git_commit(checkout.path(), "submodule".to_string()).unwrap();
    child
}

pub(super) fn kept_aside(checkout: &Checkout) -> Vec<PathBuf> {
    std::fs::read_dir(checkout.repo().path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("alera-discard-"))
        .collect()
}

fn assert_nothing_is_kept_aside(checkout: &Checkout) {
    assert!(kept_aside(checkout).is_empty());
}
