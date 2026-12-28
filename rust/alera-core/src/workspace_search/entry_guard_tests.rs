//! Replace changes only files of the workspace, by their own path.

use std::fs;
use std::os::unix::fs::symlink;

use super::paths::{is_protected_relative_path, resolve_replace_file};

#[test]
fn replace_resolves_only_files_of_the_workspace() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().canonicalize().unwrap().join("one/two");
    for name in [
        ".git/config",
        "sub/.GIT/config",
        "real/a.txt",
        "\\",
        "src/\\",
        "x\\.git",
        "a.txt",
        "A.txt",
        "../outside.txt",
    ] {
        let path = root.join(name);
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "text").unwrap();
    }
    for (target, name) in [
        (".git", "to-git"),
        ("real", "to-real"),
        ("..", "to-outside"),
    ] {
        symlink(target, root.join(name)).unwrap();
    }
    symlink("a.txt", root.join("link.txt")).unwrap();
    for name in [
        "",
        ".",
        "/",
        "  ",
        "..",
        "../outside.txt",
        ".git/config",
        ".GIT/config",
        "sub/.GIT/config",
        "to-git/config",
        "to-real/a.txt",
        "to-outside/outside.txt",
        "link.txt",
    ] {
        assert!(resolve_replace_file(&root, name).is_err(), "{name:?}");
    }
    for name in ["\\", "src/\\", "x\\.git", "a.txt", "A.txt", "real/a.txt"] {
        assert!(!is_protected_relative_path(name), "{name:?}");
        let (path, _) = resolve_replace_file(&root, name).unwrap();
        assert_eq!(path, root.join(name));
    }
}
