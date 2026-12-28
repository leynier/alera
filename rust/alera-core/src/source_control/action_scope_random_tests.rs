//! The rule of `action_scope_tests` on random repositories with a fixed seed:
//! an action changes only the file its request names, or refuses and changes
//! nothing. What each action may do to a file is checked against the index, the
//! last commit and the disk, not against the code that runs it.

use std::collections::{BTreeMap, BTreeSet};

use super::action_scope_recovery_tests::kept_aside;
use super::action_scope_tests::{raw, Checkout};
use super::*;

type Files = BTreeMap<Vec<u8>, Vec<u8>>;

/// `SOURCE_CONTROL_SCOPE_CASES` runs more repositories than the default.
const CASES: u64 = 60;
const STEPS: usize = 8;

const NAMES: &[&[u8]] = &[
    b"a.txt",
    b"A.txt",
    b"src/a.txt",
    b"src\\a.txt",
    b"SRC/a.txt",
    b"src/b.txt",
    b"Src/b.txt",
    b"\\",
    b"\\\\",
    b"\\a.txt",
    b"a\\",
    b"\\/a.txt",
    b"src/\\",
    b".\\.",
    b"x\xff.txt",
    b"x\xfe.txt",
    b"x\xef\xbf\xbd.txt",
    b"ws/a.txt",
    b"ws/A.txt",
    b"WS/a.txt",
    b"ws\\a.txt",
    b"ws/src/a.txt",
    b"ws/src\\a.txt",
    b"ws/\\",
    b"ws/x\xff.txt",
    b"ws/x\xef\xbf\xbd.txt",
    b"ws/moved.txt",
    b"moved.txt",
    b"with space.txt",
    b" lead.txt",
    b"#hash",
    b"!bang",
    b"[a].txt",
    b"plain/one.txt",
    b"plain/two.txt",
    b"plain",
    b"ws/src",
    b"src",
];

struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

struct State {
    index: Files,
    head: Files,
    disk: Files,
}

impl State {
    fn read(checkout: &Checkout) -> Self {
        let mut head = Files::new();
        let repo = checkout.repo();
        let tree = repo.head().unwrap().peel_to_tree().unwrap();
        let mut index = Index::new().unwrap();
        index.read_tree(&tree).unwrap();
        for entry in index.iter() {
            head.insert(entry.path, entry.id.as_bytes().to_vec());
        }
        let blob = |content: &Vec<u8>| {
            let id = Oid::hash_object(ObjectType::Blob, content).unwrap();
            id.as_bytes().to_vec()
        };
        let disk = checkout
            .disk()
            .iter()
            .map(|(name, content)| (name.clone(), blob(content)))
            .collect();
        Self {
            index: checkout.index(),
            head,
            disk,
        }
    }

    fn on_disk(&self, name: &[u8]) -> Option<&Vec<u8>> {
        self.disk.get([b"one/two/", name].concat().as_slice())
    }

    /// Every name or folder below [workspace] that [is_shown] accepts by its text.
    fn names(&self, workspace: &[u8], is_shown: impl Fn(&str) -> bool) -> BTreeSet<Vec<u8>> {
        let disk = self
            .disk
            .keys()
            .filter_map(|name| name.strip_prefix(b"one/two/"));
        let names = self.index.keys().chain(self.head.keys());
        names
            .map(Vec::as_slice)
            .chain(disk)
            .filter_map(|name| name.strip_prefix(workspace))
            .flat_map(|name| {
                let ends = (0..name.len()).filter(|end| name[*end] == b'/');
                ends.chain([name.len()])
                    .map(|end| name[..end].to_vec())
                    .collect::<Vec<_>>()
            })
            .filter(|name| is_shown(&shown(name)))
            .collect()
    }
}

fn shown(name: &[u8]) -> String {
    String::from_utf8_lossy(name)
        .replace('\\', "/")
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

fn changed(before: &Files, after: &Files) -> BTreeSet<Vec<u8>> {
    before
        .keys()
        .chain(after.keys())
        .filter(|name| before.get(*name) != after.get(*name))
        .cloned()
        .collect()
}

fn prepare(random: &mut Random) -> (Checkout, &'static [u8]) {
    let ignore_case = random.chance(50);
    let checkout = Checkout::new(false, &[]);
    // Few names at a time, so that look-alikes are often alone as well.
    let share = [10, 25, 60][random.below(3)];
    let write = |random: &mut Random, name: &[u8]| {
        let content = format!("one\ntwo\nthree\nfour\nfive {}\n", random.below(4));
        let path = checkout.root.join(raw(name));
        // A name can already be taken by a file or a folder.
        let _ = std::fs::create_dir_all(path.parent().unwrap());
        let _ = std::fs::write(path, content);
    };
    checkout.write("ws/keep.txt", "old");
    for name in NAMES {
        if random.chance(share) {
            write(random, name);
        }
    }
    checkout.commit_all();
    for name in NAMES {
        if random.chance(share) {
            write(random, name);
        } else if random.chance(15) {
            let _ = std::fs::remove_file(checkout.root.join(raw(name)));
        } else if random.chance(8) {
            let to = checkout.root.join(raw(NAMES[random.below(NAMES.len())]));
            let _ = std::fs::create_dir_all(to.parent().unwrap());
            let _ = std::fs::rename(checkout.root.join(raw(name)), to);
        }
    }
    if random.chance(40) {
        let _ = git_stage(checkout.path(), None);
    }
    for folder in ["inner", "ws/inner"] {
        if random.chance(20) {
            let inner = Checkout {
                outer: tempfile::tempdir().unwrap(),
                root: checkout.root.join(folder),
            };
            std::fs::create_dir(&inner.root).unwrap();
            inner.initialize(false, &["work.txt"]);
            inner.write("work.txt", "edited work");
            inner.write("new.txt", "new work");
        }
    }
    let repo = checkout.repo();
    let mut config = repo.config().unwrap();
    config.set_bool("core.ignorecase", ignore_case).unwrap();
    let workspace: &[u8] = if random.chance(30) { b"ws/" } else { b"" };
    (checkout, workspace)
}

/// Checks every single change of the index and the disk against the action.
fn check_effect(
    checkout: &Checkout,
    action: usize,
    before: &State,
    after: &State,
) -> BTreeSet<Vec<u8>> {
    let in_index = changed(&before.index, &after.index);
    let on_disk = changed(&before.disk, &after.disk)
        .into_iter()
        .map(|name| name.strip_prefix(b"one/two/").expect("outside").to_vec())
        .collect::<BTreeSet<_>>();
    match action {
        0 => assert!(on_disk.is_empty(), "stage changed {on_disk:?}"),
        1 => assert!(on_disk.is_empty(), "unstage changed {on_disk:?}"),
        _ => assert!(in_index.is_empty(), "discard changed {in_index:?}"),
    }
    for name in &in_index {
        if action == 0 && (name == b"inner" || name == b"ws/inner") {
            // Git stages another repository as its current commit.
            let inner = Repository::open(checkout.root.join(raw(name))).unwrap();
            let head = inner.head().unwrap().target().unwrap();
            assert_eq!(after.index[name], head.as_bytes());
            continue;
        }
        let source = match action {
            0 => before.on_disk(name),
            _ => before.head.get(name),
        };
        assert_eq!(after.index.get(name), source, "{}", shown(name));
    }
    for name in &on_disk {
        assert_eq!(
            after.on_disk(name),
            before.index.get(name),
            "{}",
            shown(name)
        );
    }
    in_index.into_iter().chain(on_disk).collect()
}

#[test]
fn random_actions_change_only_the_named_file() {
    let cases = std::env::var("SOURCE_CONTROL_SCOPE_CASES")
        .ok()
        .and_then(|cases| cases.parse().ok())
        .unwrap_or(CASES);
    let first = std::env::var("SOURCE_CONTROL_SCOPE_FIRST")
        .ok()
        .and_then(|first| first.parse().ok())
        .unwrap_or(0);
    let mut counts = BTreeMap::<&str, usize>::new();
    for seed in first..first + cases {
        let mut random = Random(0x5C0 + seed * 7919);
        let (checkout, prefix) = prepare(&mut random);
        let workspace = checkout.root.join(raw(prefix));
        let workspace = workspace.to_str().unwrap().to_string();
        for step in 0..STEPS {
            let before = State::read(&checkout);
            let entries = git_status(workspace.clone())
                .map(|status| status.entries)
                .unwrap_or_default();
            let text = match random.below(10) {
                0 | 1 => None,
                2 => Some(["", "/", ".", "  ", "\\"][random.below(5)].to_string()),
                3 => Some(shown(NAMES[random.below(NAMES.len())])),
                4 if !entries.is_empty() => {
                    let path = &entries[random.below(entries.len())].path;
                    Some(path.split('/').next().unwrap().to_string())
                }
                _ if !entries.is_empty() => {
                    let entry = &entries[random.below(entries.len())];
                    let old = entry.old_path.clone().filter(|_| random.chance(40));
                    Some(old.unwrap_or_else(|| entry.path.clone()))
                }
                _ => None,
            };
            let area = [
                GitChangeArea::Untracked,
                GitChangeArea::Unstaged,
                GitChangeArea::Staged,
            ][random.below(3)];
            let action = random.below(3);
            let whole_area = random.chance(50);
            let lock = checkout.root.join(".git/index.lock");
            let is_locked = random.chance(10);
            if is_locked {
                std::fs::write(&lock, "").unwrap();
            }
            let closed = ["plain", "src", "ws"][random.below(3)];
            let closed = checkout.root.join(closed);
            let is_closed = random.chance(15) && closed.is_dir();
            if is_closed {
                set_mode(&closed, 0o555);
            }
            let run = match (action, whole_area) {
                (0, false) => git_stage(workspace.clone(), text.clone()),
                (1, false) => git_unstage(workspace.clone(), text.clone()),
                (_, false) => git_discard(workspace.clone(), text.clone()),
                (0, true) => git_stage_area(workspace.clone(), area, text.clone()),
                (1, true) => git_unstage_area(workspace.clone(), area, text.clone()),
                (_, true) => git_discard_area(workspace.clone(), area, text.clone()),
            };
            if is_closed {
                set_mode(&closed, 0o755);
            }
            if is_locked {
                std::fs::remove_file(&lock).unwrap();
            }
            let label = format!("{seed}.{step} {action} {whole_area} {area:?} {text:?} {run:?}");
            println!("{label}");
            assert!(checkout.root.join(".git/HEAD").exists(), "{label}");
            let after = State::read(&checkout);
            let touched = check_effect(&checkout, action, &before, &after);
            assert!(
                !is_locked || run.is_ok() || touched.is_empty(),
                "{label} {touched:?}"
            );
            assert!(
                !touched.iter().any(|name| is_inside_another(name)),
                "{label} {touched:?}"
            );
            if let Err(error) = &run {
                check_nothing_is_lost(&label, &error.context, &checkout, &before, &after);
            }
            assert!(
                touched.iter().all(|name| name.starts_with(prefix)),
                "{label} left the workspace"
            );
            if let Some(text) = &text {
                check_target(&label, text, prefix, &entries, &before, &touched);
                let is_partial = is_closed && action == 2;
                assert!(
                    run.is_ok() || touched.is_empty() || is_partial,
                    "{label} {touched:?}"
                );
            }
            let outcome = match (&run, touched.is_empty()) {
                (Err(_), _) => "refused",
                (Ok(()), true) => "nothing to do",
                (Ok(()), false) => "changed",
            };
            *counts.entry(outcome).or_default() += 1;
        }
    }
    eprintln!("{cases} repositories {counts:?}");
    assert!(counts.values().all(|count| *count > 0) && counts.len() == 3);
}

fn set_mode(folder: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
}

fn is_inside_another(name: &[u8]) -> bool {
    name.starts_with(b"inner/") || name.starts_with(b"ws/inner/")
}

/// After an error a file Git does not track is only gone when everything that
/// had to be restored was, so when the error is about other files.
fn check_nothing_is_lost(
    label: &str,
    error: &str,
    checkout: &Checkout,
    before: &State,
    after: &State,
) {
    let is_about_others = error.ends_with("The other changes were handled.")
        || error.contains("these files could not be removed");
    for folder in kept_aside(checkout) {
        assert!(error.contains(folder.to_str().unwrap()), "{label}");
    }
    for name in before.disk.keys() {
        let name = name.strip_prefix(b"one/two/").unwrap_or(name);
        let is_kept = kept_aside(checkout)
            .iter()
            .any(|folder| folder.join(raw(name)).symlink_metadata().is_ok());
        let is_tracked = before.index.contains_key(name);
        let is_gone = after.on_disk(name).is_none() && name != b"one/outside.txt";
        assert!(
            !is_gone || is_kept || is_tracked || is_about_others,
            "{label} lost {}",
            shown(name)
        );
    }
}

/// Everything touched has to be the one name behind [text], a file below it, or
/// the other name of a rename that status showed.
fn check_target(
    label: &str,
    text: &str,
    prefix: &[u8],
    entries: &[GitChangeEntry],
    before: &State,
    touched: &BTreeSet<Vec<u8>>,
) {
    if touched.is_empty() {
        return;
    }
    let text = &shown(text.as_bytes());
    let mut names = before.names(prefix, |shown| shown == text);
    if names.is_empty() {
        // A folder that exists only in the text of the files shown inside it.
        let inside = format!("{text}/");
        names = before.names(prefix, |shown| shown.starts_with(&inside));
        let all = names.clone();
        names.retain(|name| {
            !all.iter()
                .any(|other| other != name && path_is_in_scope(name, other))
        });
    }
    assert_eq!(names.len(), 1, "{label} {names:?}");
    let name = names.first().unwrap();
    assert!(!name.is_empty(), "{label}");
    let is_below = |path: &str, folder: &str| {
        path == folder
            || path
                .strip_prefix(folder)
                .is_some_and(|rest| rest.starts_with('/'))
    };
    for path in touched {
        let path = &path[prefix.len()..];
        let is_target = path_is_in_scope(path, name);
        let is_rename = entries.iter().any(|entry| {
            entry.old_path.as_ref().is_some_and(|old| {
                (shown(path) == *old && is_below(&entry.path, text))
                    || (shown(path) == entry.path && is_below(old, text))
            })
        });
        assert!(is_target || is_rename, "{label} {}", shown(path));
    }
}
