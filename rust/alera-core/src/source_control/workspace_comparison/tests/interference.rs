//! Files that change while they are read, and comparisons that run together.

use std::{
    io::Read,
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicBool, Ordering},
};

use super::super::{checkout::count_lines, read_hook};
use super::reference::reference_comparison;
use super::*;

const VICTIM: &str = "folder/victim.txt";

type Action = fn(&Path);

const ACTIONS: &[(&str, Action)] = &[
    ("nothing", |_| {}),
    ("vanishes", |path| fs::remove_file(path).unwrap()),
    ("cannot be read", |path| {
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap()
    }),
    ("grows", |path| {
        let content = fs::read(path).unwrap();
        fs::write(path, [content.as_slice(), b"more\r\nlines\n"].concat()).unwrap()
    }),
    ("shrinks", |path| fs::write(path, "few\n").unwrap()),
    ("becomes empty", |path| fs::write(path, "").unwrap()),
    ("is replaced", |path| {
        fs::write(path, "other text\r\n".repeat(20)).unwrap()
    }),
    ("becomes a folder", |path| {
        fs::remove_file(path).unwrap();
        fs::create_dir(path).unwrap();
        fs::write(path.join("inner"), "inner\n").unwrap();
    }),
    ("becomes a link", |path| {
        fs::remove_file(path).unwrap();
        std::os::unix::fs::symlink("somewhere", path).unwrap();
    }),
    ("loses its folder", |path| {
        fs::remove_dir_all(path.parent().unwrap()).unwrap()
    }),
];

fn changed_checkout(tracked: bool, auto_convert: &str) -> Checkout {
    let checkout = Checkout::new();
    let mut config = checkout.repo().config().unwrap();
    config.set_str("core.autocrlf", auto_convert).unwrap();
    checkout.write("a.txt", "first\n");
    if tracked {
        checkout.write(VICTIM, "tracked\n".repeat(30));
    }
    checkout.commit();
    checkout.write("a.txt", "changed\n");
    checkout.write(VICTIM, "changed text\r\n".repeat(30));
    checkout.write("z.txt", "last\n");
    checkout
}

#[test]
fn a_file_that_changes_before_it_is_read_gives_the_result_of_before() {
    let mut refused = 0;
    for (what, action) in ACTIONS {
        for (tracked, auto_convert) in [
            (true, "false"),
            (false, "false"),
            (true, "true"),
            (false, "true"),
        ] {
            let once = |checkout: &Checkout| {
                let victim = checkout.full(VICTIM);
                let mut acted = false;
                move |path: &Path| {
                    if !acted && path == Path::new(VICTIM) {
                        acted = true;
                        action(&victim);
                    }
                }
            };
            let checkout = changed_checkout(tracked, auto_convert);
            let expected = reference_comparison(&checkout.path(), None, true, &mut once(&checkout));
            refused += usize::from(expected.is_err());
            for limits in [PRODUCTION, TINY, NOTHING_HELD] {
                let checkout = changed_checkout(tracked, auto_convert);
                let before = checkout.object_files();
                read_hook::set(once(&checkout));
                let result = compare(&checkout.path(), None, limits);
                read_hook::clear();
                assert_eq!(checkout.object_files(), before);
                let case = format!("{what}, tracked {tracked}, autocrlf {auto_convert}");
                match (&result, &expected) {
                    (Ok(result), Ok(expected)) => {
                        let result = &result.comparison;
                        assert_eq!(result.tree_oid, expected.tree_oid, "{case}");
                        assert_eq!(result.added, expected.added, "{case}");
                        assert_eq!(result.removed, expected.removed, "{case}");
                    }
                    (Err(result), Err(expected)) => {
                        assert_eq!(result.kind, expected.kind, "{case}")
                    }
                    (result, expected) => panic!(
                        "{case}: {:?} instead of {:?}",
                        result.as_ref().map(|result| as_json(&result.comparison)),
                        expected.as_ref().map(as_json)
                    ),
                }
            }
        }
    }
    assert!(refused > 0);
}

#[test]
fn a_size_that_no_longer_fits_is_an_error() {
    let checkout = Checkout::new();
    checkout.write("a.txt", "one\ntwo\nthree");
    let count = |size| {
        let mut content = fs::File::open(checkout.full("a.txt")).unwrap();
        let mut start = [0; 5];
        content.read_exact(&mut start).unwrap();
        count_lines(&start, content, size)
    };
    assert_eq!(count(13).unwrap(), 3);
    for size in [12, 14] {
        assert_eq!(count(size).unwrap_err().kind, GitErrorKind::Internal);
    }
}

#[test]
fn comparisons_at_the_same_time_and_during_commits_do_not_mix() {
    let checkout = Checkout::new();
    let path = checkout.path();
    for file in 0..20 {
        // As long as every later version: a size that changes during a read is
        // an error, as it always was.
        let first = format!("round - file {file}\n").repeat(9);
        checkout.write(&format!("file{file}.txt"), first);
    }
    checkout.commit();
    /// Ends the readers also when an assertion fails.
    struct StopAtEnd<'a>(&'a AtomicBool);
    impl Drop for StopAtEnd<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }
    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for limits in [PRODUCTION, TINY, NOTHING_HELD] {
            let (path, stop) = (&path, &stop);
            scope.spawn(move || {
                while !stop.load(Ordering::Relaxed) {
                    let compared = compare(path, None, limits).unwrap();
                    for change in &compared.kept.changes {
                        let new = change.new.as_ref().unwrap();
                        let content = compared.kept.contents.get(&new.id);
                        if let Some(content) = content {
                            let id = Oid::hash_object(ObjectType::Blob, content).unwrap();
                            assert_eq!(id, new.id);
                        }
                    }
                }
            });
        }
        let _stop = StopAtEnd(&stop);
        for round in 0..8 {
            for file in 0..20 {
                // Replaced in one step, so that no reader sees half of it.
                let next = checkout.full(".git/next-content");
                let place = checkout.full(&format!("file{file}.txt"));
                fs::write(&next, format!("round {round} file {file}\n").repeat(9)).unwrap();
                fs::rename(next, place).unwrap();
            }
            let snapshot = git_workspace_comparison(path.clone(), None).unwrap();
            assert_eq!(snapshot.entries.len(), 20);
            let chosen = snapshot
                .entries
                .iter()
                .step_by(2)
                .map(|entry| entry.path.clone());
            let commit = crate::source_control::git_commit_selected(
                path.clone(),
                snapshot.clone(),
                chosen.collect(),
                format!("round {round}"),
            );
            commits::commit_objects(&path, Oid::from_str(&commit.unwrap()).unwrap());
        }
    });
}
