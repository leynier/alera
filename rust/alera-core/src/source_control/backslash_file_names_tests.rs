//! On unix a backslash is an ordinary character of a file name.

use super::*;

const NAME: &str = "a\\b.txt";
const NESTED: &str = "a/b.txt";

fn text(name: &str) -> Option<String> {
    Some(name.to_string())
}

fn both(content: &str) -> Fixture {
    let fixture = Fixture::new();
    fixture.write(NAME, content);
    fixture.write(NESTED, content);
    fixture
}

#[test]
fn status_and_explorer_show_the_real_name() {
    let fixture = Fixture::new();
    fixture.write("dir/x\\y.txt", "one\n");
    let status = git_status(fixture.workspace()).unwrap();
    assert_eq!(status.entries[0].path, "dir/x\\y.txt");
    let explorer = git_explorer_status_snapshot(fixture.workspace()).unwrap();
    let paths = explorer
        .entries
        .iter()
        .map(|entry| entry.path.as_str())
        .collect::<Vec<_>>();
    assert_eq!(paths, ["dir", "dir/x\\y.txt"]);
}

#[test]
fn all_changes_shows_a_diff_for_every_row() {
    let names = [NAME, NESTED, "dir/x\\y.txt", "\\", "end\\"];
    let show = |fixture: &Fixture| {
        let rows = git_status(fixture.workspace()).unwrap().entries;
        let diff = git_diff_all(fixture.workspace(), None).unwrap();
        let mut rows = rows.into_iter().map(|row| row.path).collect::<Vec<_>>();
        let mut files = diff
            .files
            .into_iter()
            .map(|file| file.path)
            .collect::<Vec<_>>();
        rows.sort();
        files.sort();
        assert_eq!(files, rows);
        assert_eq!(files.len(), names.len());
    };
    let fixture = Fixture::new();
    for name in names {
        fixture.write(name, "one\n");
    }
    show(&fixture);
    git_stage(fixture.workspace(), None).unwrap();
    show(&fixture);
    fixture.commit();
    for name in names {
        fixture.write(name, "two\n");
    }
    show(&fixture);
}

#[test]
fn every_row_action_reaches_only_its_own_file() {
    for (name, other) in [(NAME, NESTED), (NESTED, NAME)] {
        let fixture = both("one\n");
        let workspace = fixture.workspace();
        git_stage(workspace.clone(), text(name)).unwrap();
        assert!(fixture.index_has(name.as_bytes()));
        assert!(!fixture.index_has(other.as_bytes()));
        git_unstage(workspace.clone(), text(name)).unwrap();
        assert!(!fixture.index_has(name.as_bytes()));
        git_discard(workspace.clone(), text(name)).unwrap();
        assert_eq!(fixture.on_disk(name.as_bytes()), None);
        assert_eq!(fixture.on_disk(other.as_bytes()).as_deref(), Some("one\n"));

        let fixture = both("one\n");
        fixture.commit();
        for path in [name, other] {
            fixture.write(path, "two\n");
        }
        let workspace = fixture.workspace();
        let area = GitChangeArea::Unstaged;
        git_discard_area(workspace.clone(), area, text(name)).unwrap();
        assert_eq!(fixture.on_disk(name.as_bytes()).as_deref(), Some("one\n"));
        assert_eq!(fixture.on_disk(other.as_bytes()).as_deref(), Some("two\n"));
    }
}

#[test]
fn discard_restores_names_that_start_the_same() {
    let fixture = Fixture::new();
    let names = ["d\\x/a\\b.txt", "d\\x/ab.txt", "dx/a\\b.txt", ".gitignore"];
    for name in names {
        fixture.write(name, "old\n");
    }
    fixture.commit();
    let clean = fixture.snapshot();
    for name in names {
        fixture.write(name, "changed\n");
    }
    git_discard(fixture.workspace(), text("d\\x")).unwrap();
    for (name, content) in names
        .iter()
        .zip(["old\n", "old\n", "changed\n", "changed\n"])
    {
        assert_eq!(fixture.on_disk(name.as_bytes()).as_deref(), Some(content));
    }
    for name in &names[2..] {
        git_discard(fixture.workspace(), text(name)).unwrap();
    }
    assert!(fixture.snapshot() == clean);
}

#[test]
fn a_write_never_falls_back_to_the_other_name() {
    let fixture = Fixture::new();
    fixture.write(NESTED, "precious\n");
    let before = fixture.snapshot();

    git_stage(fixture.workspace(), text(NAME)).unwrap_err();
    git_unstage(fixture.workspace(), text(NAME)).unwrap();
    git_discard(fixture.workspace(), text(NAME)).unwrap();
    assert!(fixture.snapshot() == before);
}

#[test]
fn a_selected_commit_takes_the_real_name() {
    let fixture = both("one\n");
    let comparison = git_workspace_comparison(fixture.workspace(), None).unwrap();
    git_commit_selected(
        fixture.workspace(),
        comparison,
        vec![NAME.to_string()],
        "selected".to_string(),
    )
    .unwrap();
    assert!(fixture.index_has(NAME.as_bytes()));
    assert!(!fixture.index_has(NESTED.as_bytes()));
}

/// A Windows app can still send its own separator when it reads a diff.
#[test]
fn a_diff_reads_a_backslash_as_a_separator_only_without_such_a_name() {
    let area = GitChangeArea::Untracked;
    let fixture = Fixture::new();
    fixture.write(NESTED, "nested\n");
    let diff = git_diff(fixture.workspace(), NAME.to_string(), area).unwrap();
    assert_eq!(diff.files[0].path, NESTED);

    fixture.write(NAME, "flat\n");
    let diff = git_diff(fixture.workspace(), NAME.to_string(), area).unwrap();
    assert_eq!(diff.files[0].path, NAME);
    assert!(diff.files[0].lines.iter().any(|line| line.text == "+flat"));
}
