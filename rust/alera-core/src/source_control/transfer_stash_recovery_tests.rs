//! A move that failed for another reason than a file that changed.

use super::*;

#[test]
fn an_unfinished_copy_does_not_stop_the_next_try() {
    let checkout = changed_checkout();
    let done = copy(&checkout);
    MOVES[1](&done).unwrap().unwrap();
    at(During::Swapped, || panic!("the process stops here"));
    catch_unwind(AssertUnwindSafe(|| MOVES[1](&checkout))).unwrap_err();
    no_one_writes();
    let id = Oid::hash_object(ObjectType::Blob, b"file.txt").unwrap();
    checkout.write(format!("new/.alera-copy-{id}"), "half of the");
    MOVES[1](&checkout).unwrap().unwrap();
    assert_eq!(on_disk(&checkout), on_disk(&done));
    assert!(has_no_changes_to_move(&checkout.path()).unwrap());
}

#[test]
fn files_go_back_when_nothing_more_can_be_written() {
    for take in MOVES {
        let checkout = changed_checkout();
        let open = std::fs::File::options()
            .append(true)
            .open(checkout.root.join("b.txt"))
            .unwrap();
        let git = checkout.repo().path().to_path_buf();
        at(During::Swapped, move || {
            (&open).write_all(b" and more").unwrap();
            // The committed files cannot be written a second time.
            for entry in std::fs::read_dir(&git).unwrap() {
                let path = entry.unwrap().path();
                if path.to_string_lossy().contains("alera-move-") && path.is_dir() {
                    std::fs::write(path.join("again"), "").unwrap();
                }
            }
        });
        let error = take(&checkout).unwrap_err();
        no_one_writes();
        assert!(
            error.context.starts_with("Nothing was moved"),
            "{}",
            error.context
        );
        assert_eq!(checkout.content("a.txt").as_deref(), Some("edited work"));
        assert_eq!(
            checkout.content("b.txt").as_deref(),
            Some("edited work and more")
        );
        assert_eq!(checkout.content("gone.txt"), None);
        assert_eq!(
            checkout.content("new/file.txt").as_deref(),
            Some("new work")
        );
        assert!(listed(&checkout).is_empty() && folders_aside(&checkout).is_empty());
    }
}
