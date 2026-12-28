//! A discard changes the entry at a name and never the file that a link leads
//! to, nor the other names of a file.

use std::os::unix::fs::{symlink, PermissionsExt};

use super::action_scope_recovery_tests::{add_submodule, kept_aside, with_locked_folder};
use super::action_scope_tests::{some, Checkout};
use super::*;

/// What a tracked `folder/a.txt` can be replaced by, with the file behind it.
const TARGETS: [&str; 6] = [
    "tracked.txt",
    "untracked.txt",
    "ignored.log",
    "../outside.txt",
    "missing.txt",
    "other",
];

fn checkout_with(target: &str, is_hard: bool) -> Option<Checkout> {
    let checkout = Checkout::new(false, &["folder/a.txt", "tracked.txt", "other/b.txt"]);
    checkout.write(".git/info/exclude", "*.log\n");
    checkout.write("tracked.txt", "tracked work");
    checkout.write("untracked.txt", "untracked work");
    checkout.write("ignored.log", "ignored work");
    let place = checkout.root.join("folder/a.txt");
    std::fs::remove_file(&place).unwrap();
    let source = checkout.root.join(target);
    if !is_hard {
        symlink(Path::new("..").join(target), place).unwrap();
    } else if source.is_file() {
        std::fs::hard_link(source, place).unwrap();
    } else {
        return None;
    }
    Some(checkout)
}

fn is_plain_file(checkout: &Checkout, name: &str) -> bool {
    let metadata = std::fs::symlink_metadata(checkout.root.join(name)).unwrap();
    metadata.is_file() && std::os::unix::fs::MetadataExt::nlink(&metadata) == 1
}

#[test]
fn the_file_behind_a_link_keeps_its_content() {
    for target in TARGETS {
        for is_hard in [false, true] {
            for form in 0..5 {
                let Some(checkout) = checkout_with(target, is_hard) else {
                    continue;
                };
                let (path, area) = (checkout.path(), GitChangeArea::Unstaged);
                let mut expected = checkout.disk();
                match form {
                    0 => git_discard(path, some("folder/a.txt")),
                    1 => git_discard_area(path, area, some("folder/a.txt")),
                    2 => git_discard_area(path, area, some("folder")),
                    3 => git_discard_area(path, area, None),
                    _ => git_discard(path, None),
                }
                .unwrap();
                let label = format!("{target} {is_hard} {form}");
                expected.insert(b"one/two/folder/a.txt".to_vec(), b"old".to_vec());
                if form >= 3 {
                    expected.insert(b"one/two/tracked.txt".to_vec(), b"old".to_vec());
                }
                if form == 4 {
                    expected.remove(&b"one/two/untracked.txt"[..]);
                }
                assert!(checkout.disk() == expected, "{label}");
                assert!(is_plain_file(&checkout, "folder/a.txt"), "{label}");
                assert!(kept_aside(&checkout).is_empty(), "{label}");
            }
        }
    }
}

#[test]
fn chains_and_two_names_of_one_workspace_are_told_apart() {
    let checkout = Checkout::new(false, &["a.txt", "b.txt", "c.txt"]);
    for name in ["a.txt", "b.txt"] {
        std::fs::remove_file(checkout.root.join(name)).unwrap();
    }
    symlink("b.txt", checkout.root.join("a.txt")).unwrap();
    symlink("c.txt", checkout.root.join("b.txt")).unwrap();
    checkout.write("c.txt", "edited work");
    let mut expected = checkout.disk();
    git_discard(checkout.path(), some("a.txt")).unwrap();
    expected.insert(b"one/two/a.txt".to_vec(), b"old".to_vec());
    assert!(checkout.disk() == expected);

    // Two tracked names of one edited file.
    let checkout = Checkout::new(false, &["a.txt", "b.txt"]);
    checkout.write("a.txt", "edited work");
    std::fs::remove_file(checkout.root.join("b.txt")).unwrap();
    std::fs::hard_link(checkout.root.join("a.txt"), checkout.root.join("b.txt")).unwrap();
    git_discard(checkout.path(), some("a.txt")).unwrap();
    assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
    assert_eq!(checkout.content("b.txt").as_deref(), Some("edited work"));
}

#[test]
fn a_tracked_link_gets_its_staged_target_back() {
    for new_target in ["b.txt", "../outside.txt", "missing.txt"] {
        let checkout = Checkout::new(false, &["a.txt", "b.txt"]);
        let link = checkout.root.join("link");
        symlink("a.txt", &link).unwrap();
        checkout.commit_all();
        let mut expected = checkout.disk();
        std::fs::remove_file(&link).unwrap();
        symlink(new_target, &link).unwrap();
        git_discard(checkout.path(), some("link")).unwrap();
        assert!(checkout.disk() == expected, "{new_target}");
        assert!(link.is_symlink());

        // A file in the place of the link.
        std::fs::remove_file(&link).unwrap();
        checkout.write("link", "new content");
        checkout.write("a.txt", "edited work");
        expected.insert(b"one/two/a.txt".to_vec(), b"edited work".to_vec());
        git_discard(checkout.path(), some("link")).unwrap();
        assert!(checkout.disk() == expected && link.is_symlink());
    }
}

#[test]
fn a_link_in_the_place_of_a_folder_is_only_replaced_itself() {
    let checkout = Checkout::new(false, &["folder/a.txt", "b.txt"]);
    checkout.write("../elsewhere/a.txt", "work elsewhere");
    std::fs::remove_dir_all(checkout.root.join("folder")).unwrap();
    symlink("../elsewhere", checkout.root.join("folder")).unwrap();
    let before = checkout.disk();
    git_discard(checkout.path(), some("folder/a.txt")).unwrap_err();
    git_discard_area(checkout.path(), GitChangeArea::Unstaged, None).unwrap_err();
    assert!(checkout.disk() == before);
    git_discard(checkout.path(), None).unwrap();
    assert_eq!(checkout.content("folder/a.txt").as_deref(), Some("old"));
    assert_eq!(
        checkout.content("../elsewhere/a.txt").as_deref(),
        Some("work elsewhere")
    );
}

#[test]
fn a_link_comes_back_when_the_checkout_fails() {
    // The folder that fails comes before or after the link.
    for locked in ["a-locked", "z-locked"] {
        for is_hard in [false, true] {
            let gone = format!("{locked}/gone.txt");
            let checkout = Checkout::new(false, &["m.txt", &gone]);
            std::fs::remove_file(checkout.root.join(&gone)).unwrap();
            let place = checkout.root.join("m.txt");
            std::fs::remove_file(&place).unwrap();
            let outside = checkout.root.join("../outside.txt");
            if is_hard {
                std::fs::hard_link(outside, &place).unwrap();
            } else {
                symlink("../outside.txt", &place).unwrap();
            }
            let before = checkout.disk();
            with_locked_folder(&checkout, locked, || {
                git_discard(checkout.path(), None).unwrap_err();
                assert!(checkout.disk() == before, "{locked} {is_hard}");
                assert_eq!(place.is_symlink(), !is_hard);
                assert!(kept_aside(&checkout).is_empty());
            });
        }
    }
}

/// Git lists such a file as a rename and a deleted link.
#[test]
fn a_file_moved_over_a_tracked_link_goes_back_with_the_link() {
    for form in 0..3 {
        let checkout = Checkout::new(false, &["a.txt", "b.txt"]);
        checkout.write("b.txt", "moved content");
        symlink("a.txt", checkout.root.join("link")).unwrap();
        checkout.commit_all();
        let before = checkout.disk();
        let (from, to) = (checkout.root.join("b.txt"), checkout.root.join("link"));
        std::fs::rename(from, to).unwrap();
        checkout.write("a.txt", "edited work");
        match form {
            0 => git_discard(checkout.path(), None),
            1 => git_discard_area(checkout.path(), GitChangeArea::Unstaged, None),
            _ => git_discard_area(checkout.path(), GitChangeArea::Unstaged, some("link")),
        }
        .unwrap();
        if form == 2 {
            assert_eq!(checkout.content("a.txt").as_deref(), Some("edited work"));
            checkout.write("a.txt", "old");
        }
        assert!(checkout.disk() == before, "{form}");
        assert!(checkout.root.join("link").is_symlink());
    }
}

#[test]
fn a_section_keeps_a_place_that_only_another_section_names() {
    let text = "one\ntwo\nthree\nfour\nfive\nsix\n";
    let checkout = Checkout::new(false, &["a.txt"]);
    checkout.write("old.txt", text);
    checkout.commit_all();
    let old = checkout.root.join("old.txt");
    std::fs::rename(&old, checkout.root.join("new.txt")).unwrap();
    symlink("../outside.txt", &old).unwrap();
    checkout.write("a.txt", "edited");
    let error = git_discard_area(checkout.path(), GitChangeArea::Unstaged, None).unwrap_err();
    assert!(error.context.contains("\"new.txt\""), "{}", error.context);
    assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
    assert_eq!(checkout.content("new.txt").as_deref(), Some(text));
    assert!(old.is_symlink());
    git_discard(checkout.path(), None).unwrap();
    assert_eq!(checkout.content("old.txt").as_deref(), Some(text));
    assert!(!old.is_symlink());
    assert_eq!(
        checkout.content("../outside.txt").as_deref(),
        Some("outside")
    );
}

#[test]
fn a_move_to_the_place_of_another_file_goes_back_with_it() {
    for name in ["a.txt", "link"] {
        for area in [Some(GitChangeArea::Unstaged), None] {
            let checkout = Checkout::new(false, &["b.txt"]);
            checkout.write("a.txt", "moved content");
            symlink("b.txt", checkout.root.join("link")).unwrap();
            checkout.commit_all();
            let before = checkout.disk();
            let (from, to) = (checkout.root.join("a.txt"), checkout.root.join("link"));
            std::fs::rename(from, to).unwrap();
            match area {
                Some(area) => git_discard_area(checkout.path(), area, some(name)).unwrap(),
                // Without a section Git is asked about one name only.
                None if name == "link" => continue,
                None => git_discard(checkout.path(), some(name)).unwrap(),
            }
            let expected = match area {
                Some(_) => before[&b"one/two/link"[..]].clone(),
                None => b"moved content".to_vec(),
            };
            assert_eq!(
                checkout.disk()[&b"one/two/link"[..]],
                expected,
                "{name} {area:?}"
            );
            assert_eq!(checkout.content("a.txt").as_deref(), Some("moved content"));
        }
    }
}

/// The kind that is staged differs from the one in the last commit.
#[test]
fn a_staged_change_between_file_and_link_is_restored_or_kept() {
    for is_link_staged in [true, false] {
        for on_disk in ["other link", "hard link", "missing", "file"] {
            for form in 0..4 {
                let checkout = Checkout::new(false, &["place", "a.txt", "b.txt"]);
                let place = checkout.root.join("place");
                let relink = |target: &str| {
                    let _ = std::fs::remove_file(&place);
                    symlink(target, &place).unwrap();
                };
                if is_link_staged {
                    relink("a.txt");
                } else {
                    relink("a.txt");
                    checkout.commit_all();
                    std::fs::remove_file(&place).unwrap();
                    checkout.write("place", "staged content");
                }
                git_stage(checkout.path(), some("place")).unwrap();
                let index = checkout.index();
                match on_disk {
                    "other link" => relink("../outside.txt"),
                    "hard link" => {
                        std::fs::remove_file(&place).unwrap();
                        std::fs::hard_link(checkout.root.join("../outside.txt"), &place).unwrap();
                    }
                    "missing" => std::fs::remove_file(&place).unwrap(),
                    _ => {
                        std::fs::remove_file(&place).unwrap();
                        checkout.write("place", "edited work");
                    }
                }
                checkout.write("b.txt", "edited");
                let before = checkout.disk();
                let (path, area) = (checkout.path(), GitChangeArea::Unstaged);
                let result = match form {
                    0 => git_discard(path, some("place")),
                    1 => git_discard_area(path, area, some("place")),
                    2 => git_discard_area(path, area, None),
                    _ => git_discard(path, None),
                };
                let label = format!("{is_link_staged} {on_disk} {form} {result:?}");
                let after = checkout.disk();
                let name = &b"one/two/place"[..];
                let staged = if is_link_staged {
                    "a.txt"
                } else {
                    "staged content"
                };
                match &result {
                    Ok(()) => assert_eq!(after[name], staged.as_bytes(), "{label}"),
                    Err(error) => {
                        assert!(error.context.contains("\"place\""), "{label}");
                        assert_eq!(after.get(name), before.get(name), "{label}");
                    }
                }
                assert_eq!(result.is_ok(), on_disk == "file", "{label}");
                let b = if form >= 2 { "old" } else { "edited" };
                assert_eq!(checkout.content("b.txt").as_deref(), Some(b), "{label}");
                assert_eq!(
                    checkout.content("../outside.txt").as_deref(),
                    Some("outside")
                );
                assert!(checkout.index() == index && kept_aside(&checkout).is_empty());
            }
        }
    }
}

#[test]
fn a_restored_file_has_its_staged_mode() {
    let set_mode = |path: &Path, mode| {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    for committed in [0o644, 0o755] {
        for staged in [0o644, 0o755] {
            for on_disk in [
                "edit",
                "edit with other mode",
                "link",
                "hard link",
                "missing",
            ] {
                let checkout = Checkout::new(false, &["a.sh"]);
                let place = checkout.root.join("a.sh");
                set_mode(&place, committed);
                checkout.commit_all();
                checkout.write("a.sh", "staged content");
                set_mode(&place, staged);
                git_stage(checkout.path(), None).unwrap();
                let outside = checkout.root.join("../outside.txt");
                match on_disk {
                    "edit" => checkout.write("a.sh", "edited work"),
                    "edit with other mode" => {
                        checkout.write("a.sh", "edited work");
                        set_mode(&place, staged ^ 0o111);
                    }
                    "link" => {
                        std::fs::remove_file(&place).unwrap();
                        symlink("../outside.txt", &place).unwrap();
                    }
                    "hard link" => {
                        std::fs::remove_file(&place).unwrap();
                        std::fs::hard_link(outside, &place).unwrap();
                    }
                    _ => std::fs::remove_file(&place).unwrap(),
                }
                git_discard(checkout.path(), None).unwrap();
                let mode = std::fs::symlink_metadata(&place)
                    .unwrap()
                    .permissions()
                    .mode();
                let label = format!("{committed:o} {staged:o} {on_disk} {mode:o}");
                assert_eq!(mode & 0o111 != 0, staged & 0o111 != 0, "{label}");
                assert_eq!(checkout.content("a.sh").as_deref(), Some("staged content"));
                let rows = git_status(checkout.path()).unwrap().entries;
                let is_staged = |row: &GitChangeEntry| row.area == GitChangeArea::Staged;
                assert!(rows.iter().all(is_staged), "{label} {rows:?}");
            }
        }
    }
}

#[test]
fn a_new_file_never_stands_for_a_tracked_one_in_other_case() {
    for form in 0..3 {
        let checkout = Checkout::new(true, &["Cap", "a.txt"]);
        checkout.write("Cap", "edited work");
        checkout.write("cap", "new content");
        let index = checkout.index();
        let (path, area) = (checkout.path(), GitChangeArea::Untracked);
        let result = match form {
            0 => git_discard_area(path, area, some("cap")),
            1 => git_discard_area(path, area, None),
            _ => git_discard(path, some("cap")),
        };
        let label = format!("{form} {result:?}");
        assert_eq!(
            checkout.content("Cap").as_deref(),
            Some("edited work"),
            "{label}"
        );
        assert_ne!(checkout.content("cap").as_deref(), Some("old"), "{label}");
        assert!(checkout.index() == index, "{label}");
    }
}

#[test]
fn a_file_moved_over_a_submodule_does_not_stop_a_discard_halfway() {
    let checkout = Checkout::new(false, &["a.txt"]);
    checkout.write("b.txt", "moved content");
    checkout.commit_all();
    add_submodule(&checkout, "sub");
    std::fs::remove_dir_all(checkout.root.join("sub")).unwrap();
    std::fs::rename(checkout.root.join("b.txt"), checkout.root.join("sub")).unwrap();
    checkout.write("a.txt", "edited");
    let index = checkout.index();
    let _ = git_discard(checkout.path(), None);
    assert_eq!(checkout.content("a.txt").as_deref(), Some("old"));
    let places = [checkout.content("b.txt"), checkout.content("sub")];
    let kept = places
        .iter()
        .flatten()
        .any(|content| content == "moved content");
    assert!(kept, "{places:?}");
    assert!(checkout.index() == index && kept_aside(&checkout).is_empty());
}

#[test]
fn a_submodule_keeps_the_other_names_of_its_files() {
    let checkout = Checkout::new(false, &[]);
    let child = add_submodule(&checkout, "sub");
    child.write("a.txt", "recorded");
    symlink("keep.txt", child.root.join("link")).unwrap();
    symlink("keep.txt", child.root.join("was-link")).unwrap();
    child.commit_all();
    git_stage(checkout.path(), None).unwrap();
    git_commit(checkout.path(), "recorded".to_string()).unwrap();
    for name in ["a.txt", "link", "was-link"] {
        std::fs::remove_file(child.root.join(name)).unwrap();
    }
    child.write("a.txt", "next");
    symlink("../../outside.txt", child.root.join("link")).unwrap();
    child.write("was-link", "a file now");
    child.commit_all();
    std::fs::hard_link(child.root.join("a.txt"), checkout.root.join("../same.txt")).unwrap();

    git_discard(checkout.path(), some("sub")).unwrap();
    assert_eq!(child.content("a.txt").as_deref(), Some("recorded"));
    assert_eq!(checkout.content("../same.txt").as_deref(), Some("next"));
    assert_eq!(
        checkout.content("../outside.txt").as_deref(),
        Some("outside")
    );
    for name in ["link", "was-link"] {
        let target = std::fs::read_link(child.root.join(name)).unwrap();
        assert_eq!(target, Path::new("keep.txt"));
    }
    assert!(git_status(checkout.path()).unwrap().entries.is_empty());
}
