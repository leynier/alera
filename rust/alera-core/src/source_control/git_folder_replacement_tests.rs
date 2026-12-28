use super::*;

const NAME: &str = "thing";
const FOLDER: [&str; 2] = ["thing/a.txt", "thing/b.txt"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Unstaged,
    Staged,
    RemovalStaged,
    StagedThenEdited,
}

type Write = fn(&Fixture);

fn write_file(fixture: &Fixture) {
    fixture.write(NAME, "a file now\n");
}

fn write_folder(fixture: &Fixture) {
    for (index, path) in FOLDER.iter().enumerate() {
        fixture.write(path, text(20, 90 + index));
    }
}

fn files_as_json(result: &GitDiffResult, keep: impl Fn(&str) -> bool) -> Vec<serde_json::Value> {
    let files = result.files.iter().filter(|file| keep(&file.path));
    files
        .map(|file| serde_json::to_value(file).unwrap())
        .collect()
}

fn is_replaced(path: &str) -> bool {
    path == NAME || FOLDER.contains(&path)
}

/// Replaces `thing` in every state, checks what is listed for it, and that
/// neither the other files nor a request for one file answer differently.
fn assert_replacement(
    folder_to_file: bool,
    state: State,
    expected: &[(&str, GitChangeArea, GitChangeStatus)],
) {
    for with_other_changes in [false, true] {
        let name = format!("{state:?}, other changes: {with_other_changes}");
        let fixture = Fixture::with_files(4);
        let (before, after): (Write, Write) = if folder_to_file {
            (write_folder, write_file)
        } else {
            (write_file, write_folder)
        };
        before(&fixture);
        fixture.commit_all();
        if with_other_changes {
            fixture.write("src/f000.txt", text(21, 0));
            fixture.git(&["add", "-A"]);
            fixture.write("src/f000.txt", text(22, 0));
            fixture.remove("src/f001.txt");
            fixture.write("thing.txt", "beside\n");
        }
        let others = git_diff_all(fixture.path(), None).unwrap();

        let target = fixture.root().join(NAME);
        match state {
            State::RemovalStaged => fixture.git(&["rm", "-q", "-r", NAME]),
            _ if folder_to_file => fs::remove_dir_all(&target).unwrap(),
            _ => fs::remove_file(&target).unwrap(),
        }
        after(&fixture);
        if matches!(state, State::Staged | State::StagedThenEdited) {
            fixture.git(&["add", "-A", "--", NAME]);
        }
        if state == State::StagedThenEdited {
            let edited = if folder_to_file { NAME } else { FOLDER[0] };
            fixture.write(edited, "edited again\n");
        }

        let all = assert_unchanged(&fixture.path());
        let replaced = summary(&all)
            .into_iter()
            .filter(|(path, _, _)| is_replaced(path))
            .collect::<Vec<_>>();
        assert_eq!(replaced, expected, "{name}");
        assert_eq!(
            files_as_json(&all, |path| !is_replaced(path)),
            files_as_json(&others, |_| true),
            "{name}"
        );
        for path in [NAME, FOLDER[0], FOLDER[1]] {
            let one = git_diff_all(fixture.path(), Some(path.to_string())).unwrap();
            assert_eq!(
                files_as_json(&one, |_| true),
                files_as_json(&all, |other| other == path),
                "{name}: {path}"
            );
        }
    }
}

#[test]
fn combined_diff_lists_a_folder_replaced_by_a_file() {
    use GitChangeArea::{Staged, Unstaged, Untracked};
    use GitChangeStatus::{Added, Deleted, Modified};
    let [a, b] = FOLDER;
    let new_file = (NAME, Untracked, GitChangeStatus::Untracked);
    let check = |state, expected: &[_]| assert_replacement(true, state, expected);
    check(
        State::Unstaged,
        &[new_file, (a, Unstaged, Deleted), (b, Unstaged, Deleted)],
    );
    check(
        State::RemovalStaged,
        &[new_file, (a, Staged, Deleted), (b, Staged, Deleted)],
    );
    let staged = [
        (NAME, Staged, Added),
        (a, Staged, Deleted),
        (b, Staged, Deleted),
    ];
    check(State::Staged, &staged);
    check(
        State::StagedThenEdited,
        &[&[(NAME, Unstaged, Modified)], &staged[..]].concat(),
    );
}

#[test]
fn combined_diff_lists_a_file_replaced_by_a_folder() {
    use GitChangeArea::{Staged, Unstaged, Untracked};
    use GitChangeStatus::{Added, Deleted, Modified};
    let [a, b] = FOLDER;
    let new_files = [
        (a, Untracked, GitChangeStatus::Untracked),
        (b, Untracked, GitChangeStatus::Untracked),
    ];
    let check = |state, expected: &[_]| assert_replacement(false, state, expected);
    check(
        State::Unstaged,
        &[&new_files[..], &[(NAME, Unstaged, Deleted)]].concat(),
    );
    check(
        State::RemovalStaged,
        &[&new_files[..], &[(NAME, Staged, Deleted)]].concat(),
    );
    let staged = [
        (NAME, Staged, Deleted),
        (a, Staged, Added),
        (b, Staged, Added),
    ];
    check(State::Staged, &staged);
    check(
        State::StagedThenEdited,
        &[&[(a, Unstaged, Modified)], &staged[..]].concat(),
    );
}
