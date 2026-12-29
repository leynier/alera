use git2::{Index, IndexEntry, IndexTime, Signature, Time};

use super::super::super::git_history;
use super::super::ANCESTORS_READ;
use super::*;

const FILE: u32 = 0o100644;
const EXECUTABLE: u32 = 0o100755;
const LINK: u32 = 0o120000;
const SUBMODULE: u32 = 0o160000;

type File<'a> = (&'a [u8], u32, &'a str);

fn fixture() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    repo.set_head("refs/heads/main").unwrap();
    (dir, repo)
}

/// Writes trees without a checkout, so any stored name works on any system.
fn tree(repo: &Repository, files: &[File<'_>]) -> Oid {
    let mut index = Index::new().unwrap();
    for (path, mode, text) in files {
        let entry = IndexEntry {
            ctime: IndexTime::new(0, 0),
            mtime: IndexTime::new(0, 0),
            dev: 0,
            ino: 0,
            mode: *mode,
            uid: 0,
            gid: 0,
            file_size: 0,
            id: repo.blob(text.as_bytes()).unwrap(),
            flags: 0,
            flags_extended: 0,
            path: path.to_vec(),
        };
        index.add(&entry).unwrap();
    }
    index.write_tree_to(repo).unwrap()
}

/// `order` makes the commit younger than those with a lower number.
fn commit(repo: &Repository, order: i64, tree: Oid, parents: &[Oid]) -> Oid {
    let tree = repo.find_tree(tree).unwrap();
    let parents: Vec<_> = parents
        .iter()
        .map(|id| repo.find_commit(*id).unwrap())
        .collect();
    let author = Signature::new("Test", "test@example.com", &Time::new(order * 60, 0)).unwrap();
    let parents: Vec<_> = parents.iter().collect();
    repo.commit(None, &author, &author, "test", &tree, &parents)
        .unwrap()
}

fn changed(repo: &Repository, folder: &str, old: Option<Oid>, new: Oid) -> bool {
    let parents: Vec<_> = old
        .map(|tree| commit(repo, 1, tree, &[]))
        .into_iter()
        .collect();
    let commit = repo.find_commit(commit(repo, 2, new, &parents)).unwrap();
    WorkspaceFolder::new(folder)
        .changed_by(repo, &commit)
        .unwrap()
}

#[test]
fn a_commit_changes_the_folder_only_through_a_file_inside_it() {
    let (_dir, repo) = fixture();
    let inside: File<'_> = (b"packages/app/a.txt", FILE, "a");
    let cases: &[(&str, &[File<'_>], &[File<'_>], bool)] = &[
        ("nothing", &[inside], &[inside], false),
        (
            "a file beside it",
            &[inside],
            &[inside, (b"b", FILE, "b")],
            false,
        ),
        (
            "a longer name",
            &[inside],
            &[inside, (b"packages/app-x/b", FILE, "b")],
            false,
        ),
        (
            "another case",
            &[inside],
            &[inside, (b"packages/App/b", FILE, "b")],
            false,
        ),
        (
            "its text",
            &[inside],
            &[(b"packages/app/a.txt", FILE, "b")],
            true,
        ),
        (
            "its mode",
            &[inside],
            &[(b"packages/app/a.txt", EXECUTABLE, "a")],
            true,
        ),
        (
            "file to link",
            &[inside],
            &[(b"packages/app/a.txt", LINK, "a")],
            true,
        ),
        (
            "file to submodule",
            &[inside],
            &[(b"packages/app/a.txt", SUBMODULE, "a")],
            true,
        ),
        (
            "a deep file",
            &[inside],
            &[inside, (b"packages/app/b/c/d", FILE, "d")],
            true,
        ),
        (
            "a rename out",
            &[inside],
            &[(b"packages/a.txt", FILE, "a")],
            true,
        ),
        ("a rename in", &[(b"a.txt", FILE, "a")], &[inside], true),
        (
            "a copy out",
            &[inside],
            &[inside, (b"a.txt", FILE, "a")],
            false,
        ),
        (
            "odd names",
            &[inside],
            &[inside, (b"packages/app/a \"'\n\xff", FILE, "")],
            true,
        ),
        ("a deleted folder", &[inside], &[(b"b", FILE, "b")], true),
        (
            "a file to the folder",
            &[(b"packages/app", FILE, "a")],
            &[inside],
            true,
        ),
        (
            "a folder to a link",
            &[inside],
            &[(b"packages/app", LINK, "x")],
            true,
        ),
        (
            "a parent to a file",
            &[inside],
            &[(b"packages", FILE, "x")],
            true,
        ),
        // The folder itself is a file here, so it holds none.
        (
            "the link itself",
            &[(b"packages/app", LINK, "x")],
            &[(b"packages/app", LINK, "y")],
            false,
        ),
        (
            "a new submodule",
            &[(b"b", FILE, "b")],
            &[(b"packages/app", SUBMODULE, "x")],
            false,
        ),
        (
            "a file as parent",
            &[(b"packages", FILE, "x")],
            &[(b"packages", FILE, "y")],
            false,
        ),
        (
            "never there",
            &[(b"a", FILE, "x")],
            &[(b"a", FILE, "y")],
            false,
        ),
    ];
    for (name, old, new, expected) in cases {
        let (old, new) = (tree(&repo, old), tree(&repo, new));
        let actual = changed(&repo, "packages/app", Some(old), new);
        assert_eq!(actual, *expected, "{name}");
        let back = changed(&repo, "packages/app", Some(new), old);
        assert_eq!(back, *expected, "{name}, reversed");
    }
}

#[test]
fn a_first_commit_counts_when_it_holds_the_folder() {
    let (_dir, repo) = fixture();
    let with = tree(&repo, &[(b"app/a", FILE, "a")]);
    let without = tree(&repo, &[(b"b", FILE, "b")]);
    assert!(changed(&repo, "app", None, with));
    assert!(!changed(&repo, "app", None, without));
}

#[test]
fn an_empty_folder_is_not_a_change() {
    let (_dir, repo) = fixture();
    let empty = tree(&repo, &[]);
    let nested = |inside: Oid| {
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("app", inside, 0o040000).unwrap();
        builder.write().unwrap()
    };
    let twice = nested(nested(empty));
    assert!(!changed(&repo, "app", Some(empty), nested(empty)));
    assert!(!changed(&repo, "app", Some(nested(empty)), twice));
    assert!(!changed(&repo, "app", Some(twice), empty));
    assert!(!changed(&repo, "app", None, twice));
}

#[test]
fn folders_shown_under_the_same_lossy_name_all_count() {
    let (_dir, repo) = fixture();
    let first: File<'_> = (b"caf\xe9/a", FILE, "a");
    let second: File<'_> = (b"caf\xe8/a", FILE, "a");
    let one = tree(&repo, &[first]);
    let both = tree(&repo, &[first, second]);
    let other = tree(&repo, &[second]);
    assert!(changed(&repo, "caf\u{fffd}", Some(one), both));
    assert!(changed(&repo, "caf\u{fffd}", Some(one), other));
    let beside = tree(&repo, &[first, (b"caf", FILE, "a")]);
    assert!(!changed(&repo, "caf\u{fffd}", Some(one), beside));
}

#[test]
fn a_backslash_separates_folders_only_on_windows() {
    let (_dir, repo) = fixture();
    let none = tree(&repo, &[]);
    let inside = tree(&repo, &[(b"packages\\app\\a", FILE, "a")]);
    let itself = tree(&repo, &[(b"packages\\app", FILE, "a")]);
    let on_windows = changed(&repo, "packages/app", Some(none), inside);
    assert_eq!(on_windows, cfg!(windows));
    assert!(!changed(&repo, "packages/app", Some(none), itself));
}

/// Commits beside `packages/app`, in a repository with this many other folders.
fn trees_read_beside_the_folder(folders: usize) -> usize {
    let (dir, repo) = fixture();
    let names: Vec<_> = (0..folders)
        .flat_map(|i| [format!("lib{i}/x/a"), format!("packages/p{i}/x/a")])
        .collect();
    let mut head = None;
    for order in 0..20 {
        let text = order.to_string();
        let mut files: Vec<File<'_>> = names
            .iter()
            .map(|name| (name.as_bytes(), FILE, text.as_str()))
            .collect();
        files.push((b"packages/app/src/a", FILE, "a"));
        let id = commit(&repo, order, tree(&repo, &files), head.as_slice());
        head = Some(id);
    }
    repo.reference("refs/heads/main", head.unwrap(), true, "")
        .unwrap();
    let app = dir.path().join("packages/app");
    std::fs::create_dir_all(&app).unwrap();
    TREES_READ.set(0);
    let history = git_history(app.to_string_lossy().into_owned(), None, None).unwrap();
    assert_eq!(history.items.len(), 1);
    assert!(history.items[0].parent_ids.is_empty());
    TREES_READ.get()
}

#[test]
fn commits_elsewhere_read_only_the_trees_on_the_way_to_the_folder() {
    let small = trees_read_beside_the_folder(1);
    assert_eq!(trees_read_beside_the_folder(60), small);
    // Two trees on the way, for each commit and its parent.
    assert!(small <= 20 * 2 * 2, "{small} trees");
}

#[test]
fn history_of_a_folder_keeps_its_merges_upstream_and_parents() {
    let (dir, repo) = fixture();
    let version =
        |app: &str, other: &str| tree(&repo, &[(b"app/a", FILE, app), (b"other", FILE, other)]);
    let first = commit(&repo, 1, version("1", "1"), &[]);
    let beside = commit(&repo, 2, version("1", "2"), &[first]);
    let side = commit(&repo, 3, version("2", "2"), &[beside]);
    let main = commit(&repo, 4, version("1", "3"), &[beside]);
    // The folder arrives through the second parent, so the merge counts too.
    let merge = commit(&repo, 5, version("2", "3"), &[main, side]);
    // The same merge seen from the side that changed the folder does not.
    let back = commit(&repo, 6, version("2", "3"), &[side, main]);
    let ours = commit(&repo, 7, version("2", "4"), &[merge]);
    let theirs = commit(&repo, 8, version("3", "3"), &[back]);
    repo.reference("refs/heads/main", ours, true, "").unwrap();
    repo.reference("refs/remotes/origin/main", theirs, true, "")
        .unwrap();
    let mut config = repo.config().unwrap();
    for (key, value) in [
        ("remote.origin.url", "unused"),
        ("remote.origin.fetch", "+refs/heads/*:refs/remotes/origin/*"),
        ("branch.main.remote", "origin"),
        ("branch.main.merge", "refs/heads/main"),
    ] {
        config.set_str(key, value).unwrap();
    }
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let read = |limit| {
        let app = app.to_string_lossy().into_owned();
        let history = git_history(app, Some(limit), None).unwrap();
        let items: Vec<_> = history
            .items
            .iter()
            .map(|item| (item.id.clone(), item.parent_ids.clone()))
            .collect();
        (items, history)
    };
    let id = |oid: Oid| oid.to_string();
    let (items, history) = read(50);
    assert_eq!(
        items,
        [
            (id(theirs), vec![id(side), id(first)]),
            (id(merge), vec![id(first), id(side)]),
            (id(side), vec![id(first)]),
            (id(first), vec![]),
        ]
    );
    assert!(history.has_incoming_changes && history.has_outgoing_changes);
    assert!(history.merge_base.is_some());
    assert!(!history.has_more);
    let (items, history) = read(2);
    assert_eq!(items, [(id(theirs), vec![]), (id(merge), vec![])]);
    assert!(history.has_more);
    assert_eq!(history.merge_base, None);
}

#[test]
fn looking_for_visible_parents_stops_at_the_last_visible_commit() {
    let (dir, repo) = fixture();
    let mut head = None;
    for order in 0..60 {
        let text = order.to_string();
        let files: &[File<'_>] = &[(b"app/a", FILE, text.as_str())];
        let id = commit(&repo, order, tree(&repo, files), head.as_slice());
        head = Some(id);
    }
    repo.reference("refs/heads/main", head.unwrap(), true, "")
        .unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    ANCESTORS_READ.set(0);
    let history = git_history(app.to_string_lossy().into_owned(), Some(5), None).unwrap();
    assert_eq!(history.items.len(), 5);
    assert!(history.has_more);
    assert!(history.items[4].parent_ids.is_empty());
    assert_eq!(ANCESTORS_READ.get(), 1);
}
