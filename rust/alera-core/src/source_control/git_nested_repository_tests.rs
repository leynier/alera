use super::*;

const NESTED: &str = "app/nested";

#[derive(Clone, Copy, Debug)]
enum Nested {
    Clone,
    LinkedWorktree,
    WithoutCommits,
}

/// Puts another repository in an untracked folder and checks that the combined
/// diff reads as if the folder was not there.
fn assert_left_out(nested: Nested, workspace: &str, with_other_changes: bool) {
    let name = format!("{nested:?}, in {workspace:?}, other changes: {with_other_changes}");
    let fixture = Fixture::with_files(3);
    fixture.write("app/tracked.txt", text(20, 7));
    fixture.commit_all();
    if with_other_changes {
        fixture.write("src/f000.txt", text(21, 0));
        fixture.write("app/tracked.txt", text(21, 7));
        fixture.git(&["add", "-A"]);
        fixture.write("app/tracked.txt", text(22, 7));
        fixture.write("app/nested.txt", "beside\n");
        fixture.write("app/new/file.txt", "new\n");
    }
    let path = fixture.root().join(workspace).to_string_lossy().to_string();
    let without = git_diff_all(path.clone(), None).unwrap();
    assert_eq!(without.files.is_empty(), !with_other_changes, "{name}");

    match nested {
        Nested::Clone => fixture.git(&["clone", "-q", ".", NESTED]),
        Nested::LinkedWorktree => {
            fixture.git(&["worktree", "add", "-q", "-b", "linked", NESTED]);
        }
        Nested::WithoutCommits => fixture.git(&["init", "-q", NESTED]),
    }
    fixture.write(&format!("{NESTED}/inside.txt"), "inside\n");

    let with = assert_unchanged(&path);
    assert_eq!(
        serde_json::to_value(&with).unwrap(),
        serde_json::to_value(&without).unwrap(),
        "{name}"
    );
    let folder = if workspace.is_empty() {
        NESTED
    } else {
        "nested"
    };
    let one = git_diff_all(path, Some(folder.to_string())).unwrap();
    assert!(one.files.is_empty() && !one.truncated, "{name}");
}

#[test]
fn combined_diff_leaves_out_nested_repositories() {
    for nested in [
        Nested::Clone,
        Nested::LinkedWorktree,
        Nested::WithoutCommits,
    ] {
        for workspace in ["", "app"] {
            for with_other_changes in [false, true] {
                assert_left_out(nested, workspace, with_other_changes);
            }
        }
    }
}
