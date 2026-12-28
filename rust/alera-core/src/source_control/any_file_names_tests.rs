//! Git allows every byte but `/` and NUL in a name, and one such file must not
//! hide the changes of the others.

use super::action_scope_tests::{some, Checkout};
use super::*;

const NAMES: [&str; 8] = [
    "line\nbreak.txt",
    "\n",
    "folder\n/a.txt",
    "return\r.txt",
    "tab\t.txt",
    "quote\".txt",
    "[section]",
    "end\n",
];

fn shown(checkout: &Checkout) -> Vec<String> {
    let status = git_status(checkout.path()).unwrap();
    let mut names = status
        .entries
        .into_iter()
        .map(|entry| entry.path)
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn every_name_has_its_row_and_actions() {
    let checkout = Checkout::new(false, &["a.txt"]);
    checkout.write("a.txt", "edited work");
    for name in NAMES {
        checkout.write(name, "new");
    }
    let mut expected = NAMES.map(str::to_string).to_vec();
    expected.push("a.txt".to_string());
    expected.sort();
    assert_eq!(shown(&checkout), expected);
    for name in NAMES {
        let before = checkout.disk();
        git_stage(checkout.path(), some(name)).unwrap();
        assert!(checkout.index().contains_key(name.as_bytes()), "{name:?}");
        git_unstage(checkout.path(), some(name)).unwrap();
        git_discard(checkout.path(), some(name)).unwrap();
        checkout.assert_only_changed(&before, name);
    }
    assert_eq!(shown(&checkout), ["a.txt"]);

    let checkout = Checkout::new(false, &NAMES);
    for name in NAMES {
        checkout.write(name, "edited");
    }
    assert_eq!(shown(&checkout).len(), NAMES.len());
    git_discard(checkout.path(), None).unwrap();
    assert!(shown(&checkout).is_empty());
}
