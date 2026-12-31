//! Other programs write at random while changes move. Random states with fixed
//! seeds, `STASH_CASES` and `STASH_FIRST` choose others.

use super::super::super::discard_plan_random_tests::{random_state, Random};
use super::*;

/// Every content is on the disk, in the stash or in the folder that the error
/// names, and what was written last is on the disk.
#[test]
fn random_writes_during_a_move_lose_nothing() {
    let setting =
        |name, default| std::env::var(name).map_or(default, |value| value.parse::<u64>().unwrap());
    let first = setting("STASH_FIRST", 0);
    let (mut moved, mut undone, mut kept) = (0, 0, 0);
    for case in first..first + setting("STASH_CASES", 60) {
        let mut random = Random((case + 1).wrapping_mul(0xA076_1D64_78BD_642F) | 1);
        let checkout = random_state(&mut random);
        let before = on_disk(&checkout);
        let points = [
            During::Saved,
            During::Compared,
            During::Swapped,
            During::Indexed,
        ];
        let point = points[random.below(4)];
        let names = [
            "p/a", "p/b", "q", "lib/x", "lib/y", "top", "p", "p/new", "keep.txt",
        ];
        let chosen = names.into_iter().filter(|_| random.below(4) == 0);
        let chosen = chosen.collect::<Vec<_>>();
        let written = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (root, log) = (checkout.root.clone(), written.clone());
        at(point, move || {
            for name in &chosen {
                // As an editor does: a new file takes the place of the old one.
                let draft = root.join(".git/draft");
                std::fs::write(&draft, format!("later {name}")).unwrap();
                let place = root.join(name);
                let is_link = |path: &Path| path.is_symlink();
                if !place.ancestors().any(is_link) && std::fs::rename(&draft, &place).is_ok() {
                    log.borrow_mut().push(*name);
                }
            }
        });
        let index = checkout.index();
        let result = MOVES[random.below(2)](&checkout);
        no_one_writes();
        let after = on_disk(&checkout);
        let label = format!("{case} {point:?} {:?} {result:?}", written.borrow());
        for name in written.borrow().iter() {
            let content = after
                .get(*name)
                .map(|it| String::from_utf8_lossy(it).into_owned());
            assert_eq!(content, Some(format!("later {name}")), "{label}");
        }
        let stashes = listed(&checkout);
        let aside = folders_aside(&checkout);
        match &result {
            Ok(Some(_)) => moved += 1,
            Ok(None) => {}
            Err(error) if stashes.is_empty() => {
                undone += 1;
                // libgit2 has its own words when it cannot save a stash at all.
                let is_ours = error.context.starts_with("Nothing was");
                assert!(is_ours || error.kind == GitErrorKind::Internal, "{label}");
                assert!(checkout.index() == index && aside.is_empty(), "{label}");
            }
            Err(error) => {
                kept += 1;
                assert!(error.context.contains(&stashes[0]), "{label}");
            }
        }
        let saved = stashes
            .first()
            .map(|stash| saved_contents(&checkout, stash));
        for (name, content) in &before {
            let is_written = written.borrow().contains(&name.as_str());
            let is_there = after.get(name) == Some(content)
                || saved
                    .as_ref()
                    .is_some_and(|it| it.get(name) == Some(content));
            // Written over by the other program before the move came to it.
            let is_replaced = is_written && stashes.is_empty();
            assert!(is_there || is_replaced, "{name} {label}");
        }
    }
    println!("{moved} moved, {undone} undone, {kept} kept");
    assert!(moved > 0 && undone > 0);
}
