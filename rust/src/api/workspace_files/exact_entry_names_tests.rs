//! The bridge reads an entry again after a change. It must find the entry that
//! was changed, not one whose name reads the same.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;

use super::*;

const SHOWN: &str = "bad\u{FFFD}.txt";

fn raw(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

#[test]
fn a_correct_change_returns_the_changed_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap().to_string();
    fs::write(dir.path().join(raw(b"bad\xff.txt")), "text\n").unwrap();
    fs::create_dir(dir.path().join("target")).unwrap();

    let entries = list_workspace_children(root.clone(), String::new(), false).unwrap();
    assert!(entries.iter().any(|entry| entry.relative_path == SHOWN));
    let file = read_workspace_text_file(root.clone(), SHOWN.to_string()).unwrap();
    assert_eq!(file.content, "text\n");
    let copied =
        copy_workspace_entry(root.clone(), SHOWN.to_string(), "target".to_string()).unwrap();
    assert_eq!(copied.relative_path, format!("target/{SHOWN}"));
    assert_eq!(copied.size, 5);
    let saved = write_workspace_text_file(
        root.clone(),
        SHOWN.to_string(),
        "saved text\n".to_string(),
        Some(file.content_token),
        false,
    )
    .unwrap();
    assert_eq!(saved.content, "saved text\n");
    let moved = move_workspace_entry(root.clone(), copied.relative_path, "target".to_string());
    assert!(moved.is_err());
    delete_workspace_entry(root, SHOWN.to_string(), false).unwrap();
    assert!(!dir.path().join(raw(b"bad\xff.txt")).exists());
    assert!(dir.path().join("target").join(raw(b"bad\xff.txt")).exists());
}

/// The new name can read like an entry below another folder.
#[test]
fn a_change_below_an_odd_folder_returns_the_changed_entry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap().to_string();
    let odd = dir.path().join(raw(b"dir\xff"));
    let twin = dir.path().join("dir\u{FFFD}");
    for folder in [&odd, &twin] {
        fs::create_dir(folder).unwrap();
    }
    fs::write(odd.join("old.txt"), "odd").unwrap();
    fs::write(twin.join("new.txt"), "another").unwrap();

    let renamed = rename_workspace_entry(
        root,
        "dir\u{FFFD}/old.txt".to_string(),
        "new.txt".to_string(),
    )
    .unwrap();
    assert_eq!(renamed.relative_path, "dir\u{FFFD}/new.txt");
    assert_eq!(renamed.size, 3);
    assert_eq!(fs::read_to_string(odd.join("new.txt")).unwrap(), "odd");
    assert_eq!(fs::read_to_string(twin.join("new.txt")).unwrap(), "another");
}
