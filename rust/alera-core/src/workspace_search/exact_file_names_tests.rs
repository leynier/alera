//! Replace on files whose names are not valid UTF-8.

use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::backslash_file_names_tests::replace;

const SHOWN: &str = "bad\u{FFFD}.txt";

fn raw(name: &[u8]) -> &Path {
    Path::new(OsStr::from_bytes(name))
}

#[test]
fn replace_reaches_one_odd_name_and_names_the_ones_it_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let read = |name: &[u8]| fs::read_to_string(dir.path().join(raw(name))).unwrap();
    let names: [&[u8]; 3] = [b"bad\xff.txt", b"other.txt", b"other\xff.txt"];
    for name in names {
        fs::write(dir.path().join(raw(name)), "needle\n").unwrap();
    }
    let result = replace(dir.path(), |_| true);
    assert!(result.conflicts.is_empty(), "{:?}", result.conflicts);
    assert!(names.iter().all(|name| read(name) == "pin\n"));

    for name in names {
        fs::write(dir.path().join(raw(name)), "needle\n").unwrap();
    }
    fs::write(dir.path().join(SHOWN), "needle\n").unwrap();
    let result = replace(dir.path(), |_| true);
    assert_eq!(result.files_changed, 2);
    assert_eq!(result.conflicts.len(), 2);
    for conflict in &result.conflicts {
        assert_eq!(conflict.relative_path, SHOWN);
        assert!(conflict.reason.contains(SHOWN), "{}", conflict.reason);
    }
    assert_eq!(read(names[0]), "needle\n");
    assert_eq!(read(SHOWN.as_bytes()), "needle\n");
}
