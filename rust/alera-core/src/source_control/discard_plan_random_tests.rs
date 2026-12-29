//! What a discard may take from the disk, on random states with fixed seeds:
//! content that the last commit or the index has under the same name, and files
//! that the request names. `DISCARD_CASES` runs more states than the default,
//! `DISCARD_FIRST` other ones.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{symlink, MetadataExt, PermissionsExt};

use super::action_scope_tests::Checkout;
use super::*;

pub(super) type Contents = BTreeMap<String, Vec<u8>>;

const CASES: u64 = 40;
const NAMES: [&str; 10] = [
    "p", "p/a", "p/b", "p/s/c", "q", "q/a", "q/s", "lib/x", "lib/y", "top",
];

pub(super) struct Random(pub(super) u64);

impl Random {
    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 11) % limit as u64) as usize
    }

    /// Long enough for Git to see an edited file that moved as a rename.
    pub(super) fn text(&mut self) -> String {
        (0..12)
            .map(|_| format!("line {}\n", self.below(1_000_000)))
            .collect()
    }
}

fn clear_place(checkout: &Checkout, name: &str) {
    let place = checkout.root.join(name);
    for blocker in place.ancestors().take_while(|it| *it != checkout.root) {
        let is_file = blocker.symlink_metadata().is_ok_and(|it| !it.is_dir());
        if is_file || blocker == place {
            let _ = std::fs::remove_file(blocker);
            let _ = std::fs::remove_dir_all(blocker);
        }
    }
}

/// One round of changes: new and edited files, removed ones, and files that move
/// with or without an edit, also to the place of a folder or the reverse.
fn change_files(checkout: &Checkout, random: &mut Random) {
    for _ in 0..1 + random.below(5) {
        let name = NAMES[random.below(NAMES.len())];
        let from = NAMES[random.below(NAMES.len())];
        let moved = std::fs::read_to_string(checkout.root.join(from)).ok();
        match (random.below(6), moved) {
            (0, _) => {
                let _ = std::fs::remove_file(checkout.root.join(name));
            }
            (1..=3, Some(mut text)) => {
                clear_place(checkout, from);
                clear_place(checkout, name);
                if random.below(2) == 0 {
                    text += "new work\n";
                }
                checkout.write(name, &text);
            }
            _ => {
                let text = random.text();
                clear_place(checkout, name);
                checkout.write(name, &text);
            }
        }
    }
}

/// One of [NAMES], most often one that is there.
fn pick_name(checkout: &Checkout, random: &mut Random) -> &'static str {
    let is_there = |name: &&str| {
        let metadata = checkout.root.join(name).symlink_metadata();
        metadata.is_ok_and(|metadata| !metadata.is_dir())
    };
    let there = NAMES.into_iter().filter(is_there).collect::<Vec<_>>();
    match there.is_empty() || random.below(4) == 0 {
        true => NAMES[random.below(NAMES.len())],
        false => there[random.below(there.len())],
    }
}

/// Files that become links or executable, and the reverse.
fn change_kinds(checkout: &Checkout, random: &mut Random) {
    for _ in 0..random.below(4) {
        let place = checkout.root.join(pick_name(checkout, random));
        let Ok(metadata) = place.symlink_metadata() else {
            continue;
        };
        if metadata.is_symlink() {
            std::fs::remove_file(&place).unwrap();
            std::fs::write(&place, random.text()).unwrap();
        } else if metadata.is_file() && random.below(2) == 0 {
            std::fs::remove_file(&place).unwrap();
            symlink(["top", "nowhere"][random.below(2)], &place).unwrap();
        } else if metadata.is_file() {
            let mode = metadata.permissions().mode() ^ 0o111;
            std::fs::set_permissions(&place, std::fs::Permissions::from_mode(mode)).unwrap();
        }
    }
}

/// Links and hard links in the place of files, to every kind of file. Only the
/// last step, because the steps before would write through them.
fn add_links(checkout: &Checkout, random: &mut Random) {
    for _ in 0..random.below(4) {
        let name = pick_name(checkout, random);
        let targets = [
            "top",
            "p/a",
            "lib/x.log",
            "lib",
            "nowhere",
            "../outside.txt",
            "link",
        ];
        let target = targets[random.below(targets.len())];
        clear_place(checkout, name);
        let place = checkout.root.join(name);
        if std::fs::create_dir_all(place.parent().unwrap()).is_err() {
            continue;
        }
        let source = checkout.root.join(target);
        if random.below(2) == 0 && source.is_file() && !source.is_symlink() {
            std::fs::hard_link(source, place).unwrap();
        } else {
            let up = "../".repeat(name.matches('/').count());
            symlink(format!("{up}{target}"), place).unwrap();
        }
    }
    if random.below(3) == 0 {
        let link = checkout.root.join("link");
        let _ = std::fs::remove_file(&link);
        symlink("lib/x", link).unwrap();
    }
}

pub(super) fn random_state(random: &mut Random) -> Checkout {
    let checkout = Checkout::new(false, &[]);
    checkout.write(".gitignore", "*.log\n");
    for name in ["p/a", "p/b", "q", "lib/x", "lib/y"] {
        checkout.write(name, &random.text());
    }
    change_files(&checkout, random);
    change_kinds(&checkout, random);
    symlink("top", checkout.root.join("link")).unwrap();
    checkout.commit_all();
    if random.below(3) > 0 {
        change_files(&checkout, random);
        change_kinds(&checkout, random);
        git_stage(checkout.path(), None).unwrap();
    }
    change_files(&checkout, random);
    change_kinds(&checkout, random);
    for folder in ["p", "p/s", "q", "lib"] {
        if checkout.root.join(folder).is_dir() && random.below(3) == 0 {
            checkout.write(format!("{folder}/x.log"), "ignored work");
        }
    }
    for folder in ["p", "inner"] {
        let is_free = folder == "inner" || checkout.root.join(folder).is_dir();
        if is_free && random.below(6) == 0 {
            let inner = Checkout {
                outer: tempfile::tempdir().unwrap(),
                root: checkout.root.join(folder).join("repo"),
            };
            std::fs::create_dir_all(&inner.root).unwrap();
            inner.initialize(false, &[]);
            inner.write("new.txt", "work of another repository");
        }
    }
    if random.below(2) == 0 {
        add_links(&checkout, random);
    }
    checkout
}

/// With links as links, and files with more names as such.
pub(super) fn copy(checkout: &Checkout) -> Checkout {
    fn copy_folder(from: &Path, to: &Path, copied: &mut BTreeMap<u64, PathBuf>) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let to = to.join(entry.file_name());
            let metadata = entry.metadata().unwrap();
            if metadata.is_dir() {
                copy_folder(&entry.path(), &to, copied);
            } else if metadata.is_symlink() {
                symlink(std::fs::read_link(entry.path()).unwrap(), to).unwrap();
            } else if let Some(other) = copied.get(&metadata.ino()) {
                std::fs::hard_link(other, to).unwrap();
            } else {
                std::fs::copy(entry.path(), &to).unwrap();
                copied.insert(metadata.ino(), to);
            }
        }
    }
    let outer = tempfile::tempdir().unwrap();
    copy_folder(checkout.outer.path(), outer.path(), &mut BTreeMap::new());
    let root = outer.path().join("one/two");
    Checkout { outer, root }
}

pub(super) fn on_disk(checkout: &Checkout) -> Contents {
    checkout
        .disk()
        .into_iter()
        .map(|(name, content)| {
            let name = String::from_utf8(name).unwrap();
            (name.trim_start_matches("one/two/").to_string(), content)
        })
        .collect()
}

pub(super) fn contents_of(repo: &Repository, index: &Index) -> Contents {
    index
        .iter()
        .filter_map(|entry| {
            let blob = repo.find_blob(entry.id).ok()?;
            let name = String::from_utf8(entry.path).unwrap();
            Some((name, blob.content().to_vec()))
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Form {
    Area(GitChangeArea),
    Whole,
}

/// The files that a request for [text] names, as the lists show them.
fn named_files(rows: &[GitChangeEntry], form: Form, text: Option<&str>) -> BTreeSet<String> {
    let rows = rows
        .iter()
        .filter(|row| match form {
            Form::Area(area) => row.area == area,
            Form::Whole => row.area != GitChangeArea::Staged,
        })
        .collect::<Vec<_>>();
    let is_row = |row: &&&GitChangeEntry| {
        text.is_none_or(|text| row.path == text || row.old_path.as_deref() == Some(text))
    };
    let mut named = rows.iter().filter(is_row).collect::<Vec<_>>();
    if named.is_empty() {
        let folder = format!("{}/", text.unwrap_or_default());
        named = rows
            .iter()
            .filter(|row| row.path.starts_with(&folder))
            .collect();
    }
    named.iter().map(|row| row.path.clone()).collect()
}

/// One line for each part of a state, for the message of a failure.
fn describe(
    rows: &[GitChangeEntry],
    before: &Contents,
    index: &Contents,
    after: &Contents,
    root: &Path,
) -> String {
    let line = |contents: &Contents| {
        let entries = contents.iter().map(|(name, content)| {
            let content = String::from_utf8_lossy(content);
            format!("{name}={}", content.lines().last().unwrap_or_default())
        });
        entries.collect::<Vec<_>>().join(", ")
    };
    let mode = |name: &String| {
        let metadata = root.join(name).symlink_metadata().ok()?;
        Some(format!("{name}:{:o}", metadata.permissions().mode()))
    };
    let rows = rows
        .iter()
        .map(|row| {
            format!(
                "{:?} {:?} {} from {:?}",
                row.area, row.status, row.path, row.old_path
            )
        })
        .collect::<Vec<_>>();
    format!(
        "\nrows {rows:#?}\nbefore {}\nindex {}\nafter {}\nmodes {:?}",
        line(before),
        line(index),
        line(after),
        after.keys().filter_map(mode).collect::<Vec<_>>()
    )
}

fn check(checkout: &Checkout, rows: &[GitChangeEntry], form: Form, text: Option<&str>) {
    let checkout = copy(checkout);
    let repo = checkout.repo();
    let index = contents_of(&repo, &repo.index().unwrap());
    let mut head = Index::new().unwrap();
    head.read_tree(&repo.head().unwrap().peel_to_tree().unwrap())
        .unwrap();
    let head = contents_of(&repo, &head);
    let (index_before, before) = (checkout.index(), on_disk(&checkout));
    let path = checkout.path();
    let result = match form {
        Form::Area(area) => git_discard_area(path, area, text.map(str::to_string)),
        Form::Whole => git_discard(path, text.map(str::to_string)),
    };
    let after = on_disk(&checkout);
    let named = named_files(rows, form, text);
    let label = describe(rows, &before, &index, &after, checkout.root.as_path());
    let label = format!("{form:?} {text:?} {result:?} {label}");

    assert!(checkout.index() == index_before, "index changed: {label}");
    for (name, content) in &before {
        let is_gone = after.get(name) != Some(content);
        let is_saved = [&head, &index]
            .iter()
            .any(|saved| saved.get(name) == Some(content));
        assert!(
            !is_gone || is_saved || named.contains(name),
            "lost {name}: {label}"
        );
    }
    for (name, content) in &after {
        let is_restored = index.get(name) == Some(content);
        assert!(
            before.get(name) == Some(content) || is_restored,
            "wrote {name}: {label}"
        );
    }
    let entries = repo.index().unwrap();
    let has_staged_mode = |name: &String| {
        let staged = entries.get_path(Path::new(name), 0).map(|entry| entry.mode);
        let metadata = checkout.root.join(name).symlink_metadata();
        staged.zip(metadata.ok()).is_none_or(|(staged, metadata)| {
            let is_executable = metadata.permissions().mode() & 0o111 != 0;
            match staged {
                0o120000 => metadata.is_symlink(),
                _ => metadata.is_file() && is_executable == (staged == 0o100755),
            }
        })
    };
    let is_done = |name: &String| after.get(name) == index.get(name) && has_staged_mode(name);
    match (&result, text) {
        (Err(_), Some(_)) => assert!(after == before, "changed after a refusal: {label}"),
        (Err(error), None) => {
            for name in &named {
                let is_done = is_done(name);
                // A move that is kept is told by its new name.
                let moves = rows
                    .iter()
                    .filter(|row| row.old_path.as_ref() == Some(name))
                    .map(|row| &row.path);
                let is_told = moves
                    .chain([name])
                    .any(|name| error.context.contains(&format!("\"{name}\"")));
                assert!(is_done || is_told, "not told about {name}: {label}");
            }
        }
        (Ok(()), _) => {
            for name in &named {
                assert!(is_done(name), "{name}: {label}");
            }
            if (form, text) == (Form::Whole, None) {
                let tracked = index.iter().all(|(name, it)| after.get(name) == Some(it));
                assert!(tracked, "not restored: {label}");
            }
        }
    }
}

#[test]
fn a_discard_takes_only_saved_content_and_named_files() {
    let setting =
        |name, default| std::env::var(name).map_or(default, |value| value.parse::<u64>().unwrap());
    let first = setting("DISCARD_FIRST", 0);
    let (mut requests, mut renames) = (0, 0);
    for case in first..first + setting("DISCARD_CASES", CASES) {
        println!("case {case}");
        let mut random = Random((case + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let checkout = random_state(&mut random);
        let rows = git_status(checkout.path()).unwrap().entries;
        let mut texts = BTreeSet::from(["p".to_string(), "q".to_string(), "lib".to_string()]);
        for row in rows.iter().filter(|row| row.area != GitChangeArea::Staged) {
            renames += usize::from(row.old_path.is_some());
            texts.insert(row.path.clone());
            texts.extend(row.old_path.clone());
        }
        let texts = texts.iter().map(|text| Some(text.as_str())).chain([None]);
        for text in texts {
            for form in [
                Form::Area(GitChangeArea::Unstaged),
                Form::Area(GitChangeArea::Untracked),
                Form::Whole,
            ] {
                requests += 1;
                check(&checkout, &rows, form, text);
            }
        }
    }
    println!("{requests} requests, {renames} renames");
    assert!(renames > 0);
}
