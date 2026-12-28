//! Explorer actions on names that are not valid UTF-8. Every case compares all
//! names and contents on disk, so a change to another entry fails.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::*;

const ODD: &[u8] = b"bad\xff.txt";
const TWIN: &[u8] = b"bad\xfe.txt";
const SHOWN: &str = "bad\u{FFFD}.txt";

fn raw(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new(files: &[&[u8]]) -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fixture.write(b"target/keep.txt");
        for file in files {
            fixture.write(file);
        }
        fixture
    }

    fn root(&self) -> &str {
        self.dir.path().to_str().unwrap()
    }

    /// Every file holds its own name, so a snapshot shows where it came from.
    fn write(&self, name: &[u8]) {
        let path = self.dir.path().join(raw(name));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }

    fn files(&self) -> BTreeMap<Vec<u8>, Vec<u8>> {
        fn read(root: &Path, directory: &Path, files: &mut BTreeMap<Vec<u8>, Vec<u8>>) {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    read(root, &path, files);
                } else {
                    let name = path.strip_prefix(root).unwrap().as_os_str().as_bytes();
                    files.insert(name.to_vec(), fs::read(&path).unwrap());
                }
            }
        }
        let mut files = BTreeMap::new();
        read(self.dir.path(), self.dir.path(), &mut files);
        files
    }

    /// Expects exactly these files, each as (name, original name).
    fn assert_files(&self, expected: &[(&[u8], &[u8])]) {
        let mut expected = expected
            .iter()
            .map(|(name, content)| (name.to_vec(), content.to_vec()))
            .collect::<BTreeMap<_, _>>();
        expected.insert(b"target/keep.txt".to_vec(), b"target/keep.txt".to_vec());
        assert_eq!(self.files(), expected);
    }
}

type Outcome = (&'static str, Result<(), WorkspaceFileError>);

fn entry_actions(root: &str, path: &str) -> Vec<Outcome> {
    vec![
        (
            "rename",
            rename_workspace_entry(root, path, "new.txt").map(drop),
        ),
        ("copy", copy_workspace_entry(root, path, "target").map(drop)),
        ("duplicate", copy_workspace_entry(root, path, "").map(drop)),
        ("move", move_workspace_entry(root, path, "target").map(drop)),
        ("delete", delete_workspace_entry(root, path, false)),
        ("trash", delete_workspace_entry(root, path, true)),
        (
            "write",
            write_workspace_file(root, path, b"new", None, true).map(drop),
        ),
        (
            "read",
            read_workspace_file_range(root, path, 0, 8).map(drop),
        ),
    ]
}

fn assert_refused(fixture: &Fixture, shown: &str, outcomes: Vec<Outcome>) {
    let before = fixture.files();
    for (action, outcome) in outcomes {
        let error = outcome.expect_err(action);
        assert_eq!(error.kind, WorkspaceFileErrorKind::InvalidPath, "{action}");
        assert!(error.context.contains(shown), "{action}: {}", error.context);
    }
    assert_eq!(fixture.files(), before);
}

#[test]
fn one_odd_name_is_reached_by_every_action() {
    let fixture = Fixture::new(&[ODD]);
    let root = fixture.root();
    let range = read_workspace_file_range(root, SHOWN, 0, 64).unwrap();
    assert_eq!(range.bytes, ODD);
    write_workspace_file(root, SHOWN, b"saved", None, true).unwrap();
    fixture.assert_files(&[(ODD, b"saved")]);

    let copied = copy_workspace_entry(root, SHOWN, "").unwrap();
    assert_eq!(copied.relative_path, "bad\u{FFFD} copy.txt");
    copy_workspace_entry(root, SHOWN, "target").unwrap();
    let copies: [(&[u8], &[u8]); 2] = [
        (b"bad\xff copy.txt", b"saved"),
        (b"target/bad\xff.txt", b"saved"),
    ];
    fixture.assert_files(&[(ODD, b"saved"), copies[0], copies[1]]);

    delete_workspace_entry(root, SHOWN, false).unwrap();
    fixture.assert_files(&copies);
    move_workspace_entry(root, "target/bad\u{FFFD}.txt", "").unwrap();
    fixture.assert_files(&[copies[0], (ODD, b"saved")]);
    rename_workspace_entry(root, SHOWN, "good.txt").unwrap();
    fixture.assert_files(&[copies[0], (b"good.txt", b"saved")]);
}

#[test]
fn two_names_that_read_the_same_are_refused() {
    for other in [SHOWN.as_bytes(), TWIN] {
        let fixture = Fixture::new(&[ODD, other]);
        assert_refused(&fixture, SHOWN, entry_actions(fixture.root(), SHOWN));
    }
}

#[test]
fn a_real_replacement_character_name_keeps_working() {
    let fixture = Fixture::new(&[SHOWN.as_bytes()]);
    let root = fixture.root();
    move_workspace_entry(root, SHOWN, "target").unwrap();
    fixture.assert_files(&[(format!("target/{SHOWN}").as_bytes(), SHOWN.as_bytes())]);
    delete_workspace_entry(root, &format!("target/{SHOWN}"), false).unwrap();
    fixture.assert_files(&[]);
}

#[test]
fn a_folder_on_the_way_is_matched_exactly() {
    let shown = "dir\u{FFFD}";
    let inside = "dir\u{FFFD}/a.txt";
    let odd = &b"dir\xff/a.txt"[..];
    let fixture = Fixture::new(&[odd, b"new.txt"]);
    let root = fixture.root();
    let children = list_workspace_children(root, shown, false).unwrap();
    assert_eq!(children[0].relative_path, inside);
    create_workspace_file(root, shown, "made.txt").unwrap();
    create_workspace_directory(root, shown, "sub").unwrap();
    copy_workspace_entry(root, "new.txt", shown).unwrap();
    move_workspace_entry(root, "new.txt", "dir\u{FFFD}/sub").unwrap();
    rename_workspace_entry(root, inside, "b.txt").unwrap();
    fixture.assert_files(&[
        (b"dir\xff/b.txt", odd),
        (b"dir\xff/made.txt", b""),
        (b"dir\xff/new.txt", b"new.txt"),
        (b"dir\xff/sub/new.txt", b"new.txt"),
    ]);

    let twin = format!("{shown}/a.txt");
    let fixture = Fixture::new(&[odd, twin.as_bytes(), b"new.txt"]);
    let root = fixture.root();
    assert_refused(&fixture, inside, entry_actions(root, inside));
    let outcomes = vec![
        (
            "list",
            list_workspace_children(root, shown, false).map(drop),
        ),
        ("create", create_workspace_file(root, shown, "x").map(drop)),
        (
            "create folder",
            create_workspace_directory(root, shown, "x").map(drop),
        ),
        (
            "copy into",
            copy_workspace_entry(root, "new.txt", shown).map(drop),
        ),
        (
            "move into",
            move_workspace_entry(root, "new.txt", shown).map(drop),
        ),
        ("rename", rename_workspace_entry(root, shown, "x").map(drop)),
        (
            "copy",
            copy_workspace_entry(root, shown, "target").map(drop),
        ),
        (
            "move",
            move_workspace_entry(root, shown, "target").map(drop),
        ),
        ("delete", delete_workspace_entry(root, shown, false)),
    ];
    assert_refused(&fixture, shown, outcomes);
}

#[test]
fn no_action_makes_a_second_entry_with_the_same_text() {
    let odd_in_target = &b"target/bad\xff.txt"[..];
    let fixture = Fixture::new(&[odd_in_target, SHOWN.as_bytes(), b"a.txt"]);
    let root = fixture.root();
    let before = fixture.files();
    for outcome in [
        move_workspace_entry(root, SHOWN, "target"),
        rename_workspace_entry(root, "a.txt", SHOWN),
        create_workspace_file(root, "target", SHOWN),
        create_workspace_directory(root, "target", SHOWN),
        // The dialog confirmed without a change must not rewrite the bytes.
        rename_workspace_entry(root, "target/bad\u{FFFD}.txt", SHOWN),
    ] {
        assert_eq!(
            outcome.unwrap_err().kind,
            WorkspaceFileErrorKind::AlreadyExists
        );
    }
    assert_eq!(fixture.files(), before);

    copy_workspace_entry(root, SHOWN, "target").unwrap();
    let copy = "target/bad\u{FFFD} copy.txt";
    assert_eq!(fixture.files()[copy.as_bytes()], SHOWN.as_bytes());
}

#[test]
fn folders_keep_the_exact_names_inside_them() {
    let fixture = Fixture::new(&[b"dir/bad\xff.txt", b"dir/bad\xfe.txt"]);
    let root = fixture.root();
    copy_workspace_entry(root, "dir", "target").unwrap();
    move_workspace_entry(root, "dir", "target/dir").unwrap();
    fixture.assert_files(&[
        (b"target/dir/bad\xff.txt", b"dir/bad\xff.txt"),
        (b"target/dir/bad\xfe.txt", b"dir/bad\xfe.txt"),
        (b"target/dir/dir/bad\xff.txt", b"dir/bad\xff.txt"),
        (b"target/dir/dir/bad\xfe.txt", b"dir/bad\xfe.txt"),
    ]);
    delete_workspace_entry(root, "target/dir", false).unwrap();
    fixture.assert_files(&[]);
}
