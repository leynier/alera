//! What is remembered between a comparison and the diff of one of its files.

use super::super::kept_comparisons::KeptComparisons;
use super::*;

fn key(workspace: &str, tree: &str) -> ComparisonKey {
    ComparisonKey {
        workspace: workspace.into(),
        base_oid: "base".into(),
        tree_oid: tree.into(),
    }
}

fn holding(files: &[(u32, usize)]) -> KeptComparison {
    let contents = files.iter().map(|(number, size)| {
        let id = Oid::hash_object(ObjectType::Blob, &number.to_be_bytes()).unwrap();
        (id, vec![0; *size].into())
    });
    KeptComparison {
        contents: contents.collect(),
        ..KeptComparison::default()
    }
}

#[test]
fn all_checkouts_share_one_limit() {
    const MIB: usize = 1024 * 1024;
    let mut kept = KeptComparisons::default();
    for number in 0..10 {
        kept.keep(
            key(&format!("/{number}"), "tree"),
            holding(&[(number, 10 * MIB)]),
        );
        assert!(kept.bytes() <= 32 * MIB);
        // The first checkout is looked at all the time.
        assert!(kept.find(&key("/0", "tree")).is_some());
    }
    assert!(kept.find(&key("/9", "tree")).is_some());
    assert!(kept.find(&key("/8", "tree")).is_some());
    assert!(kept.find(&key("/7", "tree")).is_none());
}

#[test]
fn comparisons_that_follow_each_other_share_what_did_not_change() {
    const MIB: usize = 1024 * 1024;
    let mut kept = KeptComparisons::default();
    for number in 1..=20 {
        let files = [(0, 20 * MIB), (number, 1024)];
        kept.keep(key("/one", &number.to_string()), holding(&files));
    }
    assert!(kept.find(&key("/one", "1")).is_some());
    assert_eq!(kept.bytes(), 20 * MIB + 20 * 1024);
}

fn first_patch(path: &str, snapshot: &GitWorkspaceComparison) -> Result<String, GitError> {
    let file = snapshot.entries[0].path.clone();
    let diff = git_workspace_comparison_diff(path.to_string(), snapshot.clone(), file)?;
    let lines = diff.files[0].lines.iter().map(|line| line.text.as_str());
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

#[test]
fn a_forgotten_comparison_is_made_again_only_for_the_same_files() {
    let checkout = Checkout::new();
    let path = checkout.path();
    checkout.write("a.txt", "one\n");
    checkout.commit();
    checkout.write("a.txt", "two\n");
    let snapshot = git_workspace_comparison(path.clone(), None).unwrap();
    let shown = first_patch(&path, &snapshot).unwrap();
    assert!(shown.contains("+two"));
    let forget = || kept_comparisons().forget(&comparison_key(&path, &snapshot));

    forget();
    assert_eq!(first_patch(&path, &snapshot).unwrap(), shown);

    forget();
    checkout.write("a.txt", "three\n");
    let error = first_patch(&path, &snapshot).unwrap_err();
    assert_eq!(error.kind, GitErrorKind::Conflict);

    // Once the compared state is a commit, the repository has all of it.
    checkout.write("a.txt", "two\n");
    checkout.commit();
    checkout.write("a.txt", "three\n");
    assert_eq!(first_patch(&path, &snapshot).unwrap(), shown);
}

#[test]
fn a_large_new_file_shows_the_patch_of_the_whole_file() {
    let checkout = Checkout::new();
    let path = checkout.path();
    checkout.write("a.txt", "one\n");
    checkout.commit();
    let mut text = String::new();
    for number in 0..260_000 {
        text.push_str(&format!("line {number} of a log\r\n"));
    }
    checkout.write("new.log", &text);
    checkout.write("one-line.txt", "x".repeat(5 << 20));
    checkout.write("new.bin", [text.as_bytes(), b"\0"].concat());
    checkout.write("zero.bin", vec![0; 5 << 20]);
    for auto_convert in ["false", "true"] {
        let mut config = checkout.repo().config().unwrap();
        config.set_str("core.autocrlf", auto_convert).unwrap();
        let before = checkout.object_files();
        let compared = compare(&path, None, PRODUCTION).unwrap();
        assert!(compared.kept.contents.is_empty());
        let patches = compared.kept.changes.iter().map(|change| {
            let patch = patch_text(&path, &compared.kept, change).unwrap();
            (change.shown_path(), change.counts.is_none(), patch)
        });
        let patches = patches.collect::<Vec<_>>();
        assert_eq!(patches.len(), 4);
        assert_eq!(checkout.object_files(), before);

        let expected = reference::reference_comparison(&path, None, true, &mut |_| {}).unwrap();
        assert_eq!(as_json(&compared.comparison), as_json(&expected));
        for (file, is_binary, patch) in patches {
            let expected = reference::reference_patch(&path, &expected, &file, true);
            // The dialog has no text for a binary file, so none is made unless
            // the repository has it.
            let is_left_out = is_binary && patch.0.is_empty();
            assert!(
                is_left_out || patch == expected,
                "{file} with autocrlf {auto_convert}"
            );
        }
    }
}

#[test]
fn a_large_file_that_changed_has_no_patch() {
    let checkout = Checkout::new();
    let path = checkout.path();
    checkout.write("a.txt", "one\n");
    checkout.commit();
    checkout.write("new.log", "text\n".repeat(1 << 20));
    let snapshot = git_workspace_comparison(path.clone(), None).unwrap();
    assert!(first_patch(&path, &snapshot).unwrap().contains("+text"));
    checkout.write("new.log", "else\n".repeat(1 << 20));
    let error = first_patch(&path, &snapshot).unwrap_err();
    assert_eq!(error.kind, GitErrorKind::Conflict);
}
