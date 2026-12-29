//! Attributes can make Git write a file otherwise than the stash holds it. Then
//! the stash is kept, unless only the line endings of a text differ.

use super::*;

const ATTRIBUTES: [&str; 11] = [
    "",
    "* text\n",
    "* -text\n",
    "* text=auto\n",
    "* eol=crlf\n",
    "* eol=lf\n",
    "* text eol=crlf\n",
    "* text eol=lf\n",
    "* binary\n",
    "* ident\n",
    "* text=auto eol=crlf ident\n",
];

const MIXED: &[u8] = b"one\r\ntwo\nthree\n";

/// A stash that holds [content] for `file`, a commit of [attributes] after it,
/// and what the stash holds of the file.
fn stashed(
    content: &[u8],
    attributes: &str,
    autocrlf: &str,
    is_tracked: bool,
) -> (Checkout, Vec<u8>) {
    let checkout = checkout(&[]);
    let path = checkout.root.join("file");
    if is_tracked {
        std::fs::write(&path, b"\0before").unwrap();
        checkout.commit_all();
    }
    let mut config = checkout.repo().config().unwrap();
    config.set_str("core.autocrlf", autocrlf).unwrap();
    std::fs::write(&path, content).unwrap();
    save(&checkout);
    checkout.write(".gitattributes", attributes);
    git_in_dir(&checkout.root, &["add", ".gitattributes"]).unwrap();
    git_in_dir(
        &checkout.root,
        &["commit", "-q", "--allow-empty", "-m", "attributes"],
    )
    .unwrap();
    let repo = checkout.repo();
    let stash = repo.find_commit(Oid::from_str(&stashes(&checkout)[0]).unwrap());
    let stash = stash.unwrap();
    let part = if is_tracked {
        stash
    } else {
        stash.parent(2).unwrap()
    };
    let entry = part.tree().unwrap().get_path(Path::new("file")).unwrap();
    let held = repo.find_blob(entry.id()).unwrap().content().to_vec();
    (checkout, held)
}

/// Whether a pop kept the stash. It may drop it only when [is_back] says so.
fn pop_keeps_or_brings_back(
    content: &[u8],
    is_tracked: bool,
    is_back: impl Fn(&[u8], &[u8]) -> bool,
) -> usize {
    let mut dropped = 0;
    for attributes in ATTRIBUTES {
        for autocrlf in ["true", "input", "false"] {
            for with_index in [false, true] {
                let (checkout, held) = stashed(content, attributes, autocrlf, is_tracked);
                let result = match with_index {
                    true => stash_pop(&checkout.path()),
                    false => git_stash_pop(checkout.path(), 0, None),
                };
                let label = format!("{attributes:?} {autocrlf} {is_tracked} {result:?}");
                let is_listed = !stashes(&checkout).is_empty();
                assert_eq!(result.is_err(), is_listed, "{label}");
                if let Err(error) = &result {
                    let is_said = error.context.contains("the same line ending: \"file\"");
                    assert_eq!(is_said, content == MIXED, "{label}");
                }
                if !is_listed {
                    dropped += 1;
                    let found = std::fs::read(checkout.root.join("file")).unwrap();
                    assert!(is_back(&held, &found), "{label}");
                }
            }
        }
    }
    dropped
}

#[test]
fn a_stash_is_kept_when_a_binary_file_differs() {
    let mut late = b"a line\n".repeat(2000);
    late.extend(b"\0a\r\nb\nc");
    let contents: [&[u8]; 5] = [
        b"\0one\ntwo\r\nthree",
        b"\0one\ntwo\n",
        b"\0one\r\ntwo\r\n",
        b"\0 $Id: words$ \n",
        &late,
    ];
    for content in contents {
        for is_tracked in [false, true] {
            let dropped =
                pop_keeps_or_brings_back(content, is_tracked, |held, found| held == found);
            assert!(dropped > 0);
        }
    }
}

#[test]
fn a_stash_is_kept_when_more_than_line_endings_of_a_text_differ() {
    let lines = |bytes: &[u8]| {
        String::from_utf8(bytes.to_vec())
            .unwrap()
            .replace("\r\n", "\n")
    };
    for content in ["one\r\ntwo\r\n", "one\ntwo\n", "one\rtwo\nthree\n"] {
        for is_tracked in [false, true] {
            let dropped =
                pop_keeps_or_brings_back(content.as_bytes(), is_tracked, |held, found| {
                    lines(held) == lines(found)
                });
            // All lines got the same ending, so every stash is back.
            assert_eq!(dropped, ATTRIBUTES.len() * 3 * 2, "{content:?}");
        }
    }
    // Git writes the id over the words, and the words are only in the stash.
    let words = b"$Id: words of a person$\n";
    pop_keeps_or_brings_back(words, false, |held, found| lines(held) == lines(found));
}

#[test]
fn a_stash_is_kept_when_only_it_has_two_kinds_of_line_endings() {
    for is_tracked in [false, true] {
        let all = ATTRIBUTES.len() * 3 * 2;
        // Git can give all lines the same ending already when it saves them.
        let dropped = pop_keeps_or_brings_back(MIXED, is_tracked, |held, found| {
            held == found || !held.contains(&b'\r')
        });
        assert!(dropped > 0 && dropped < all, "{dropped}");
    }
}
