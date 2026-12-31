//! No action on an entry reaches the workspace folder, Git's own folder, or
//! anything outside, and none follows a link to another entry. Every case
//! compares each file and link from two folders above the workspace on.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::*;
use crate::workspace_files as files;

type Files = BTreeMap<PathBuf, Vec<u8>>;

struct Fixture {
    outer: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new(names: &[&str]) -> Self {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("one/two");
        fs::create_dir_all(&root).unwrap();
        fs::write(outer.path().join("one/outside.txt"), "outside").unwrap();
        let fixture = Self { outer, root };
        for name in [".git/HEAD", ".git/config", "keep.txt"].iter().chain(names) {
            fixture.write(name, name);
        }
        fixture
    }

    fn write(&self, name: &str, content: &str) {
        let path = self.root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn link(&self, target: &str, name: &str) {
        symlink(target, self.root.join(name)).unwrap();
    }

    fn workspace(&self) -> &str {
        self.root.to_str().unwrap()
    }

    /// Folders end in a slash and links hold their target.
    fn snapshot(&self) -> Files {
        fn read(root: &Path, folder: &Path, found: &mut Files) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_path_buf();
                if let Ok(target) = fs::read_link(&path) {
                    let target = format!("-> {}", target.display());
                    found.insert(name, target.into_bytes());
                } else if path.is_dir() {
                    found.insert(name.join(""), Vec::new());
                    read(root, &path, found);
                } else {
                    found.insert(name, fs::read(&path).unwrap());
                }
            }
        }
        let mut found = Files::new();
        read(self.outer.path(), self.outer.path(), &mut found);
        found
    }

    /// Every action that changes or takes away the entry at [path].
    fn act_on(&self, path: &str) -> Vec<(&'static str, Result<(), WorkspaceFileError>)> {
        let root = self.workspace();
        vec![
            (
                "rename",
                files::rename_workspace_entry(root, path, "other").map(drop),
            ),
            (
                "move",
                files::move_workspace_entry(root, path, "target").map(drop),
            ),
            (
                "copy",
                files::copy_workspace_entry(root, path, "target").map(drop),
            ),
            ("trash", self.trash(path)),
            ("delete", files::delete_workspace_entry(root, path, false)),
        ]
    }

    /// The real trash is never used: reaching it counts as a deletion.
    fn trash(&self, path: &str) -> Result<(), WorkspaceFileError> {
        super::mutations::delete_entry_with(self.workspace(), path, true, |path| {
            fs::write(self.root.join("trashed"), path.to_string_lossy().as_bytes()).unwrap();
            Ok(())
        })
    }

    /// Every action that puts an entry into [folder].
    fn put_into(&self, folder: &str) -> Vec<(&'static str, Result<(), WorkspaceFileError>)> {
        let root = self.workspace();
        vec![
            (
                "create",
                files::create_workspace_file(root, folder, "new").map(drop),
            ),
            (
                "create folder",
                files::create_workspace_directory(root, folder, "new").map(drop),
            ),
            (
                "copy into",
                files::copy_workspace_entry(root, "keep.txt", folder).map(drop),
            ),
            (
                "move into",
                files::move_workspace_entry(root, "keep.txt", folder).map(drop),
            ),
        ]
    }

    fn assert_all_refused(&self, results: Vec<(&str, Result<(), WorkspaceFileError>)>, path: &str) {
        for (action, result) in results {
            assert!(result.is_err(), "{action} {path:?}");
        }
    }
}

#[test]
fn the_root_and_the_folder_of_git_are_never_an_entry() {
    let fixture = Fixture::new(&["target/x", "sub/.GIT/config"]);
    let before = fixture.snapshot();
    for path in [
        "",
        ".",
        "./",
        "./.",
        "/",
        "//",
        "..",
        "../two",
        "../outside.txt",
        "sub/../keep.txt",
        ".git",
        ".git/config",
        ".GIT",
        "./.git",
        "sub/.GIT",
        "sub/.GIT/config",
        "  ",
        "\\",
        "\\\\",
    ] {
        fixture.assert_all_refused(fixture.act_on(path), path);
        assert!(fixture.snapshot() == before, "{path:?}");
    }
    for folder in ["/", "..", ".git", ".GIT", "sub/.GIT", "  ", "\\"] {
        fixture.assert_all_refused(fixture.put_into(folder), folder);
        assert!(fixture.snapshot() == before, "{folder:?}");
    }
}

#[test]
fn no_entry_gets_the_name_of_a_protected_folder() {
    let fixture = Fixture::new(&["a.txt", "folder/x"]);
    let before = fixture.snapshot();
    let workspace = fixture.workspace();
    for name in [".git", ".GIT", " .git ", ".hg", ".svn"] {
        for path in ["a.txt", "folder", "folder/x"] {
            let error = files::rename_workspace_entry(workspace, path, name).unwrap_err();
            assert_eq!(
                error.kind,
                WorkspaceFileErrorKind::ProtectedPath,
                "{path} {name}"
            );
        }
        files::create_workspace_file(workspace, "folder", name).unwrap_err();
        files::create_workspace_directory(workspace, "folder", name).unwrap_err();
        assert!(fixture.snapshot() == before, "{name}");
    }
}

#[test]
fn a_link_on_the_way_is_refused() {
    for target in [".git", "..", "../..", ".", "real"] {
        let fixture = Fixture::new(&["target/x", "real/HEAD", "real/two", "HEAD"]);
        fixture.link(target, "link");
        fixture.write("nested/keep", "");
        fixture.link(&format!("../{target}"), "nested/link");
        let before = fixture.snapshot();
        for path in [
            "link/HEAD",
            "link/two",
            "link/one",
            "nested/link/HEAD",
            "link/.git",
        ] {
            fixture.assert_all_refused(fixture.act_on(path), path);
            assert!(fixture.snapshot() == before, "{target} {path}");
        }
        if target != "." && target != "real" {
            fixture.assert_all_refused(fixture.put_into("link"), target);
            assert!(fixture.snapshot() == before, "{target}");
        }
    }
}

#[test]
fn an_action_on_a_link_never_reaches_its_target() {
    for target in ["real.txt", "gone.txt", "../outside.txt", ".git", "."] {
        let fixture = Fixture::new(&["target/x", "real.txt"]);
        fixture.link(target, "link");
        let mut expected = fixture.snapshot();
        let link = expected.remove(Path::new("one/two/link")).unwrap();
        files::rename_workspace_entry(fixture.workspace(), "link", "renamed").unwrap();
        expected.insert(PathBuf::from("one/two/renamed"), link);
        assert!(fixture.snapshot() == expected, "{target}");
        files::delete_workspace_entry(fixture.workspace(), "renamed", false).unwrap();
        expected.remove(Path::new("one/two/renamed"));
        assert!(fixture.snapshot() == expected, "{target}");
    }
}

#[test]
fn a_link_without_a_target_still_holds_its_name() {
    for target in ["gone.txt", "../gone.txt"] {
        let fixture = Fixture::new(&["a.txt", "folder/x"]);
        fixture.link(target, "folder/a.txt");
        fixture.link(target, "taken");
        let before = fixture.snapshot();
        let workspace = fixture.workspace();
        files::rename_workspace_entry(workspace, "a.txt", "taken").unwrap_err();
        files::move_workspace_entry(workspace, "a.txt", "folder").unwrap_err();
        files::create_workspace_file(workspace, "", "taken").unwrap_err();
        assert!(fixture.snapshot() == before);

        let copy = files::copy_workspace_entry(workspace, "a.txt", "folder").unwrap();
        assert_eq!(copy.relative_path, "folder/a copy.txt");
        let mut expected = before;
        let copy = PathBuf::from("one/two/folder/a copy.txt");
        expected.insert(copy, b"a.txt".to_vec());
        assert!(fixture.snapshot() == expected);
    }
}

#[test]
fn names_that_look_alike_are_changed_one_by_one() {
    let names = [
        "\\", "\\\\", "src/\\", "src/a", "src\\a", "a.txt", "A.txt", "Dir/x", "dir/x", " a.txt",
    ];
    for name in names {
        let fixture = Fixture::new(&names);
        let mut expected = fixture.snapshot();
        let key = Path::new("one/two").join(name);
        let folder = key.parent().unwrap().to_path_buf();
        let workspace = fixture.workspace();
        files::rename_workspace_entry(workspace, name, "other").unwrap();
        let content = expected.remove(&key).unwrap();
        expected.insert(folder.join("other"), content);
        assert!(fixture.snapshot() == expected, "rename {name}");
        let renamed = folder.strip_prefix("one/two").unwrap().join("other");
        files::delete_workspace_entry(workspace, renamed.to_str().unwrap(), false).unwrap();
        expected.remove(&folder.join("other"));
        assert!(fixture.snapshot() == expected, "delete {name}");
    }
    let fixture = Fixture::new(&["a.txt", "A.txt"]);
    let before = fixture.snapshot();
    files::rename_workspace_entry(fixture.workspace(), "a.txt", "A.txt").unwrap_err();
    assert!(fixture.snapshot() == before);
}
