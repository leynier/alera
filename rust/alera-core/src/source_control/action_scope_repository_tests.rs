//! The rule of `action_scope_tests` for Commit Selected, Stash and submodules.

use super::action_scope_tests::Checkout;
use super::*;

#[test]
fn a_selected_commit_takes_only_the_chosen_file() {
    let commit = |checkout: &Checkout, text: &str| {
        let comparison = git_workspace_comparison(checkout.path(), None)?;
        git_commit_selected(
            checkout.path(),
            comparison,
            vec![text.to_string()],
            "selected".to_string(),
        )
    };
    for (ignore_case, name, other) in [(true, "a.txt", "A.txt"), (true, "dir/a.txt", "Dir/a.txt")] {
        let checkout = Checkout::new(ignore_case, &[name]);
        checkout.write(name, "edited work");
        checkout.write(other, "new work");
        let before = (checkout.index(), checkout.disk());
        let head = checkout.repo().head().unwrap().target();
        commit(&checkout, name).unwrap_err();
        assert!((checkout.index(), checkout.disk()) == before);
        assert_eq!(checkout.repo().head().unwrap().target(), head);
    }
    let checkout = Checkout::new(false, &["b.txt"]);
    checkout.write("src\\a.txt", "new");
    checkout.write("b.txt", "edited work");
    let index = checkout.index();
    checkout.write("src/a.txt", "new work");
    commit(&checkout, "src\\a.txt").unwrap();
    let mut after = checkout.index();
    assert!(after.remove(&b"src\\a.txt"[..]).is_some());
    assert!(after == index);
}

#[test]
fn a_stash_refuses_files_git_mixes_up() {
    let checkout = Checkout::new(true, &["A.txt", "a.txt"]);
    checkout.write("A.txt", "work on A");
    checkout.write("a.txt", "work on a");
    let before = (checkout.index(), checkout.disk());
    git_stash(checkout.path()).unwrap_err();
    assert!((checkout.index(), checkout.disk()) == before);

    // Stashed while Git still told them apart.
    let set_ignore_case = |value| {
        let mut config = checkout.repo().config().unwrap();
        config.set_bool("core.ignorecase", value).unwrap();
    };
    set_ignore_case(false);
    git_stash(checkout.path()).unwrap();
    set_ignore_case(true);
    let stashed = (checkout.index(), checkout.disk());
    git_stash_pop(checkout.path(), 0, None).unwrap_err();
    assert!((checkout.index(), checkout.disk()) == stashed);
    assert_eq!(git_list_stashes(checkout.path()).unwrap().len(), 1);
    set_ignore_case(false);
    git_stash_pop(checkout.path(), 0, None).unwrap();
    assert!(checkout.disk() == before.1);
}

#[test]
fn a_submodule_is_reached_only_by_its_own_name() {
    let checkout = Checkout::new(false, &[]);
    let paths = ["lib/sub", "lib\\sub"];
    let mut modules = String::new();
    let mut heads = Vec::new();
    for (number, path) in paths.iter().enumerate() {
        let root = checkout.root.join(path);
        std::fs::create_dir_all(&root).unwrap();
        let child = Checkout {
            outer: tempfile::tempdir().unwrap(),
            root,
        };
        child.initialize(false, &[]);
        let escaped = path.replace('\\', "\\\\");
        modules += &format!("[submodule \"m{number}\"]\n\tpath = {escaped}\n\turl = ./m{number}\n");
        heads.push(child);
    }
    checkout.write(".gitmodules", &modules);
    let repo = checkout.repo();
    let mut index = repo.index().unwrap();
    for path in paths.iter().chain([&".gitmodules"]) {
        index.add_path(Path::new(path)).unwrap();
    }
    index.write().unwrap();
    git_commit(checkout.path(), "submodules".to_string()).unwrap();
    let heads = heads
        .iter()
        .map(|child| {
            child.write("keep.txt", "next");
            (child, child.commit_all())
        })
        .collect::<Vec<_>>();
    let head = |number: usize| {
        let child: &Checkout = heads[number].0;
        child.repo().head().unwrap().target().unwrap()
    };
    let before = checkout.index();
    for path in paths {
        git_stage(checkout.path(), Some(path.to_string())).unwrap();
        let mut staged = checkout.index();
        staged.insert(path.into(), before[path.as_bytes()].clone());
        assert!(staged == before, "{path}");
        git_unstage(checkout.path(), Some(path.to_string())).unwrap();
        assert!(checkout.index() == before, "{path}");
    }
    git_discard(checkout.path(), Some(paths[1].to_string())).unwrap();
    assert_eq!(head(0), heads[0].1);
    assert_eq!(head(1).as_bytes(), before[paths[1].as_bytes()]);
    git_discard(checkout.path(), Some(paths[0].to_string())).unwrap();
    assert_eq!(head(0).as_bytes(), before[paths[0].as_bytes()]);
}
