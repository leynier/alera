//! A stash keeps every byte it takes from the disk, and a pop replaces nothing
//! that Git does not track. Random states with fixed seeds, `STASH_CASES` and
//! `STASH_FIRST` choose others.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;

use super::super::action_scope_tests::Checkout;
use super::super::discard_plan_random_tests::{
    contents_of, copy, on_disk, random_state, Contents, Random,
};
use super::*;

const CASES: u64 = 60;

fn stash_commits(checkout: &Checkout) -> Vec<Oid> {
    let mut found = Vec::new();
    let mut repo = checkout.repo();
    repo.stash_foreach(|_, _, oid| {
        found.push(*oid);
        true
    })
    .unwrap();
    found
}

/// Every content that Git holds: the commit, the index and all parts of [stash].
fn saved_contents(repo: &Repository, stash: Option<Oid>) -> Vec<Contents> {
    let mut commits = vec![repo.head().unwrap().peel_to_commit().unwrap()];
    if let Some(stash) = stash {
        let stash = repo.find_commit(stash).unwrap();
        commits.extend(stash.parents());
        commits.push(stash);
    }
    let mut saved = vec![contents_of(repo, &repo.index().unwrap())];
    for commit in commits {
        let mut index = Index::new().unwrap();
        index.read_tree(&commit.tree().unwrap()).unwrap();
        saved.push(contents_of(repo, &index));
    }
    saved
}

fn lost_files(before: &Contents, after: &Contents, saved: &[Contents]) -> Vec<String> {
    before
        .iter()
        .filter(|(name, content)| after.get(*name) != Some(*content))
        .filter(|(name, content)| !saved.iter().any(|it| it.get(*name) == Some(*content)))
        .map(|(name, _)| name.clone())
        .collect()
}

fn show(contents: &Contents) -> Vec<String> {
    let line = |content: &[u8]| {
        String::from_utf8_lossy(content)
            .lines()
            .last()
            .map(str::to_string)
    };
    contents
        .iter()
        .map(|(name, content)| format!("{name}={}", line(content).unwrap_or_default()))
        .collect()
}

/// What Git does without any check.
fn plain_stash(checkout: &Checkout, flags: git2::StashFlags) -> Result<Oid, git2::Error> {
    let signature = Signature::now("Test", "test@example.com").unwrap();
    checkout.repo().stash_save(&signature, "test", Some(flags))
}

/// The files of each part of a stash: the work tree, the index, the untracked.
fn parts_of(checkout: &Checkout, stash: Oid) -> [Contents; 3] {
    let repo = checkout.repo();
    let stash = repo.find_commit(stash).unwrap();
    let parts = [
        Some(stash.clone()),
        stash.parent(1).ok(),
        stash.parent(2).ok(),
    ];
    parts.map(|commit| {
        let mut index = Index::new().unwrap();
        if let Some(commit) = commit {
            index.read_tree(&commit.tree().unwrap()).unwrap();
        }
        contents_of(&repo, &index)
    })
}

/// Whether a folder took the place of a tracked file.
fn has_folder_in_place(state: &Checkout) -> bool {
    let before = on_disk(state);
    let has_folder = |name: Vec<u8>| {
        let inside = format!("{}/", String::from_utf8(name).unwrap());
        before.keys().any(|other| other.starts_with(&inside))
    };
    state.index().into_keys().any(has_folder)
}

/// The installed Git takes the same files, saves the same and leaves the same.
/// It answers with an error for some states, for example a file in the place of
/// a staged folder.
fn assert_like_git(state: &Checkout, checkout: &Checkout, stash: Oid, label: &str) -> bool {
    // Where a folder took the place of a tracked file, Git counts that file as
    // unchanged and saves the files in the folder without taking them.
    if has_folder_in_place(state) {
        return false;
    }
    let before = on_disk(state);
    let other = copy(state);
    let arguments = ["stash", "push", "--include-untracked"];
    if crate::git_cli::git_in_dir(&other.root, &arguments).is_err() {
        return false;
    }
    let (ours, theirs) = (on_disk(checkout), on_disk(&other));
    let state_repo = state.repo();
    let base = saved_contents(&state_repo, None);
    let shown = format!(
        "{label}\nhead {:?}\nindex {:?}\nours {:?}\ngit {:?}",
        show(&base[1]),
        show(&base[0]),
        show(&ours),
        show(&theirs)
    );

    assert!(ours == theirs, "disk {shown}");
    let names = |checkout: &Checkout| {
        checkout
            .index()
            .into_keys()
            .map(|it| String::from_utf8(it).unwrap())
            .collect::<Vec<_>>()
    };
    assert!(
        checkout.index() == other.index(),
        "index {:?} {:?} {shown}",
        names(checkout),
        names(&other)
    );
    let mut ours = parts_of(checkout, stash);
    let mut theirs = parts_of(&other, stash_commits(&other)[0]);
    // A new file that was staged and then deleted can count as still there.
    for parts in [&mut ours, &mut theirs] {
        parts[0].retain(|name, _| before.contains_key(name));
    }
    let shown = |parts: &[Contents; 3]| parts.each_ref().map(show);
    assert!(
        ours == theirs,
        "stash {:#?} git {:#?} {label}",
        shown(&ours),
        shown(&theirs)
    );
    true
}

/// Whether [name] is on the disk as in the index, or not at all.
fn is_known(checkout: &Checkout, name: &str) -> bool {
    let place = checkout.root.join(name);
    let staged = contents_of(&checkout.repo(), &checkout.repo().index().unwrap());
    let is_link = |path: &Path| path.is_symlink();
    if place.ancestors().skip(1).any(is_link) || place.symlink_metadata().is_err() {
        return !place
            .ancestors()
            .skip(1)
            .any(|it| it.is_file() || it.is_symlink());
    }
    if place.is_dir() && !place.is_symlink() {
        // Folders without a file in them hold no edits.
        let inside = format!("{name}/");
        return !on_disk(checkout).keys().any(|it| it.starts_with(&inside));
    }
    // A changed mode is an edit too, and links have none.
    let index = checkout.repo().index().unwrap();
    let mode = index
        .get_path(Path::new(name), 0)
        .map(|entry| entry.mode & 0o100);
    let is_same_mode =
        place.is_symlink() || mode == Some(place.metadata().unwrap().permissions().mode() & 0o100);
    is_same_mode && on_disk(checkout).get(name) == staged.get(name)
}

#[test]
fn a_stash_keeps_what_it_takes_and_a_pop_replaces_nothing_else() {
    let setting =
        |name, default| std::env::var(name).map_or(default, |value| value.parse::<u64>().unwrap());
    let first = setting("STASH_FIRST", 0);
    let (mut stashed, mut refused, mut popped, mut pops_refused) = (0, 0, 0, 0);
    let mut compared = 0;
    for case in first..first + setting("STASH_CASES", CASES) {
        let mut random = Random((case + 1).wrapping_mul(0xD129_0D3B_2A35_7B1D) | 1);
        let state = random_state(&mut random);
        if random.below(4) == 0 {
            // A file that is not tracked any more and still there.
            let repo = state.repo();
            let mut index = repo.index().unwrap();
            let name = ["p/a", "lib/x", "q"][random.below(3)];
            let _ = index.remove_path(Path::new(name));
            index.write().unwrap();
        }
        // And one that Git was told not to look at, edited or left out or neither.
        let (mut is_edited, mut is_restored, mut is_flagged) = (false, false, false);
        let tracked = state.index().into_keys().collect::<Vec<_>>();
        if random.below(4) == 0 && !tracked.is_empty() {
            let name = String::from_utf8(tracked[random.below(tracked.len())].clone()).unwrap();
            let flag = ["--skip-worktree", "--assume-unchanged"][random.below(2)];
            git_in_dir(&state.root, &["update-index", flag, &name]).unwrap();
            let place = state.root.join(&name);
            let is_file = place.is_file() && !place.ancestors().any(Path::is_symlink);
            match random.below(3) {
                0 if is_file => {
                    // The other names of a file are not edited.
                    std::fs::remove_file(&place).unwrap();
                    std::fs::write(&place, "local settings").unwrap();
                }
                1 if is_file => std::fs::remove_file(&place).unwrap(),
                _ => {}
            }
            is_edited = !is_known(&state, &name);
            is_flagged = true;
            // `git stash` writes a missing file of this kind again, a move does not.
            // Without its `.gitignore` libgit2 takes ignored files for new ones.
            is_restored = (flag == "--assume-unchanged" || name == ".gitignore")
                && place.symlink_metadata().is_err();
        }
        for with_untracked in [false, true] {
            let checkout = copy(&state);
            let (index, before) = (checkout.index(), on_disk(&checkout));
            let saved = saved_contents(&checkout.repo(), None);
            let result = match with_untracked {
                true => crate::git::stash_for_handoff(&checkout.path()).map(|it| it.is_some()),
                false => match git_stash(checkout.path()) {
                    Err(error) if error.kind == GitErrorKind::NothingToCommit => Ok(false),
                    other => other.map(|()| true),
                },
            };
            let label = format!("{case} {with_untracked} {result:?} {:?}", show(&before));
            let stash = stash_commits(&checkout).first().copied();
            let after = on_disk(&checkout);
            assert!(result.is_err() || !is_edited, "{label}");
            match result {
                Err(_) => {
                    refused += 1;
                    let is_same = checkout.index() == index && after == before;
                    assert!(is_same && stash.is_none(), "{label}");
                    // Only where Git itself would lose something. Whether it keeps
                    // a file that only the last commit knows depends on the files
                    // beside it, so such a file is always refused.
                    let checkout = copy(&state);
                    let only_committed = saved[1]
                        .keys()
                        .any(|name| !saved[0].contains_key(name) && before.contains_key(name));
                    // Or through a link, which can also lead to no file at all.
                    let repo = checkout.repo();
                    let head = repo.head().unwrap().peel_to_tree().unwrap();
                    let is_other_link = |name: &String| {
                        let place = checkout.root.join(name);
                        let mode = head.get_path(Path::new(name)).unwrap().filemode();
                        (place.is_symlink() && mode != 0o120000)
                            || place.ancestors().skip(1).any(Path::is_symlink)
                    };
                    let has_link = saved[1].keys().any(is_other_link);
                    // And a staged file with a folder in its place, which only a
                    // later pop would lose.
                    let has_folder = with_untracked && has_folder_in_place(&state);
                    if has_link || only_committed || has_folder || is_edited {
                        continue;
                    }
                    let flags = match with_untracked {
                        true => git2::StashFlags::INCLUDE_UNTRACKED,
                        false => git2::StashFlags::DEFAULT,
                    };
                    if let Ok(stash) = plain_stash(&checkout, flags) {
                        let mut kept = saved_contents(&checkout.repo(), Some(stash));
                        kept.extend(saved);
                        let lost = lost_files(&before, &on_disk(&checkout), &kept);
                        assert!(!lost.is_empty(), "refused for nothing: {label}");
                    }
                    continue;
                }
                Ok(false) => {
                    assert!(after == before, "{label}");
                    continue;
                }
                Ok(true) => stashed += 1,
            }
            let mut kept = saved_contents(&checkout.repo(), stash);
            kept.extend(saved);
            let lost = lost_files(&before, &after, &kept);
            assert!(lost.is_empty(), "lost {lost:?}: {label}");

            if with_untracked && !is_restored {
                compared += usize::from(assert_like_git(&state, &checkout, stash.unwrap(), &label));
            }

            // Straight after it a pop does what Git does, and brings all back.
            let (plain, checked) = (copy(&checkout), copy(&checkout));
            let mut options = StashApplyOptions::new();
            let expected = plain.repo().stash_pop(0, Some(&mut options));
            let result = git_stash_pop(checked.path(), 0, None);
            let back = on_disk(&checked);
            let label = format!("{label} {result:?} {expected:?} {:?}", show(&back));
            // Only where a folder took the place of a staged file, or the stash holds
            // a file that Git was told not to look at, it refuses more.
            // Also where that is a file of the last commit, or the other way round.
            let has_folder = has_folder_in_place(&state)
                || saved_contents(&state.repo(), None)[1].keys().any(|name| {
                    let inside = format!("{name}/");
                    before.keys().any(|other| {
                        other.starts_with(&inside) || name.starts_with(&format!("{other}/"))
                    })
                });
            assert!(
                result.is_ok() == expected.is_ok()
                    || ((has_folder || is_flagged) && result.is_err()),
                "{label}"
            );
            if result.is_ok() {
                assert!(back == on_disk(&plain), "{label}");
                let contents = back.values().collect::<BTreeSet<_>>();
                let missing = before
                    .iter()
                    .find(|(_, content)| !contents.contains(content));
                assert!(missing.is_none(), "{missing:?} is gone: {label}");
            }

            // New work before the pop, some of it ignored or in the way.
            checkout.write(
                ".git/info/exclude",
                ["", "p\nq\nlib\ntop\n"][random.below(2)],
            );
            for name in ["p/a", "q/a", "top", "p", "p/new", "lib"] {
                let place = checkout.root.join(name);
                let is_file = |path: &Path| {
                    path.symlink_metadata()
                        .is_ok_and(|metadata| !metadata.is_dir())
                };
                let is_free =
                    place.symlink_metadata().is_err() && !place.ancestors().skip(1).any(is_file);
                if is_free && random.below(4) == 0 {
                    checkout.write(name, "work before the pop");
                }
            }
            let (index, before) = (
                contents_of(&checkout.repo(), &checkout.repo().index().unwrap()),
                on_disk(&checkout),
            );
            let result = match (with_untracked, random.below(2)) {
                (false, _) => git_stash_pop(checkout.path(), 0, None),
                (true, 0) => crate::git::stash_pop(&checkout.path()),
                _ => crate::git::apply_handoff_stash(&checkout.path(), &stash.unwrap().to_string()),
            };
            let after = on_disk(&checkout);
            let label = format!(
                "{case} {with_untracked} {result:?} before {:?} after {:?}",
                show(&before),
                show(&after)
            );
            let lost = lost_files(&before, &after, &[index]);
            assert!(lost.is_empty(), "replaced {lost:?}: {label}");
            match result {
                Ok(()) => popped += 1,
                Err(_) => {
                    pops_refused += 1;
                    assert!(!stash_commits(&checkout).is_empty(), "{label}");
                }
            }
        }
    }
    println!("{compared} compared with git, {stashed} stashed, {refused} refused, {popped} popped, {pops_refused} refused");
    assert!(compared > 0 && stashed > 0 && refused > 0 && popped > 0 && pops_refused > 0);
}
