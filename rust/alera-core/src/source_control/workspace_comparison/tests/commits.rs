//! A commit of selected files after a comparison that stored nothing.

use std::collections::BTreeSet;

use super::super::read_hook;
use super::*;
use crate::source_control::{git_commit, git_commit_selected, git_stage};

/// Every object of the store. The checkouts here have no packs of their own.
pub(super) fn object_ids(checkout: &Checkout) -> BTreeSet<Oid> {
    let mut ids = BTreeSet::new();
    let repo = checkout.repo();
    let odb = repo.odb().unwrap();
    odb.foreach(|id| {
        ids.insert(*id);
        true
    })
    .unwrap();
    ids
}

/// The objects of [commit] without its parents, all read from the store.
pub(super) fn commit_objects(path: &str, commit: Oid) -> BTreeSet<Oid> {
    let repo = open_repo(path).unwrap();
    let odb = repo.odb().unwrap();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    let mut ids = BTreeSet::from([commit, tree.id()]);
    tree.walk(git2::TreeWalkMode::PreOrder, |_, entry| {
        if entry.kind() != Some(ObjectType::Commit) {
            odb.read(entry.id()).unwrap();
            ids.insert(entry.id());
        }
        git2::TreeWalkResult::Ok
    })
    .unwrap();
    ids
}

fn large_text() -> String {
    (0..200_000)
        .map(|line| format!("line {line} of a large file\r\n"))
        .collect()
}

fn choose(checkout: &Checkout, files: &[&str]) -> Result<Oid, GitError> {
    let path = checkout.path();
    let snapshot = git_workspace_comparison(path.clone(), None).unwrap();
    commit_chosen(&path, snapshot, files)
}

fn commit_chosen(
    path: &str,
    snapshot: GitWorkspaceComparison,
    files: &[&str],
) -> Result<Oid, GitError> {
    let files = files.iter().map(|file| file.to_string()).collect();
    git_commit_selected(path.to_string(), snapshot, files, "chosen".into())
        .map(|commit| Oid::from_str(&commit).unwrap())
}

#[test]
fn only_the_chosen_files_reach_the_repository() {
    let checkout = Checkout::new();
    checkout.write("kept/a.txt", "one\n");
    checkout.write("moved.txt", "text that moves\n".repeat(20));
    checkout.write("gone.txt", "gone\n");
    checkout.commit();
    let before = object_ids(&checkout);
    checkout.write("kept/a.txt", "two\n");
    checkout.write("kept/left.txt", "not chosen\n");
    checkout.write("large.log", large_text());
    checkout.write("large-left.log", large_text() + "not chosen");
    fs::remove_file(checkout.full("gone.txt")).unwrap();
    fs::remove_file(checkout.full("moved.txt")).unwrap();
    checkout.write("new.txt", "text that moves\n".repeat(20) + "end\n");

    let snapshot = git_workspace_comparison(checkout.path(), None).unwrap();
    assert_eq!(object_ids(&checkout), before);
    let files = ["kept/a.txt", "large.log", "new.txt", "gone.txt"];
    let commit = commit_chosen(&checkout.path(), snapshot, &files).unwrap();

    let reachable = commit_objects(&checkout.path(), commit);
    let added = object_ids(&checkout);
    let added = added.difference(&before).copied().collect::<BTreeSet<_>>();
    assert!(added.is_subset(&reachable));
    // The commit, its two folders and three files.
    assert_eq!(added.len(), 6);
    let repo = checkout.repo();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    let blob = |name| {
        let entry = tree.get_path(Path::new(name)).unwrap();
        repo.find_blob(entry.id()).unwrap().content().to_vec()
    };
    assert_eq!(blob("kept/a.txt"), b"two\n");
    assert!(blob("large.log") == large_text().as_bytes());
    for name in ["gone.txt", "moved.txt", "kept/left.txt", "large-left.log"] {
        assert!(tree.get_path(Path::new(name)).is_err(), "{name}");
    }
}

#[test]
fn a_commit_has_the_files_git_would_store() {
    let checkout = Checkout::new();
    checkout.write(".gitattributes", "*.id ident\n*.raw -text\n");
    checkout.commit();
    let mut config = checkout.repo().config().unwrap();
    config.set_str("core.autocrlf", "true").unwrap();
    let files = [
        "large.log",
        "large.id",
        "large.raw",
        "small.txt",
        "small.id",
    ];
    for file in files {
        let text = if file.starts_with("large") {
            large_text()
        } else {
            "small\r\n".into()
        };
        checkout.write(file, format!("$Id: 1234 $\r\n{text}"));
    }
    let commit = choose(&checkout, &files).unwrap();
    commit_objects(&checkout.path(), commit);
    let repo = checkout.repo();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    for file in files {
        let stored = tree.get_path(Path::new(file)).unwrap().id();
        assert_eq!(
            stored,
            repo.blob_path(&checkout.full(file)).unwrap(),
            "{file}"
        );
    }
    // Nothing is left to commit, so the index agrees with the files too.
    let rest = git_workspace_comparison(checkout.path(), None).unwrap();
    assert!(rest.entries.is_empty());
    assert_eq!(rest.tree_oid, rest.index_oid);
}

#[test]
fn a_file_that_changed_since_the_comparison_is_not_committed() {
    let checkout = Checkout::new();
    let head = {
        checkout.write("large.log", "small at first\n");
        checkout.commit()
    };
    checkout.write("large.log", large_text());
    let index = fs::read(checkout.full(".git/index")).unwrap();
    let before = object_ids(&checkout);
    let snapshot = git_workspace_comparison(checkout.path(), None).unwrap();
    // Changed while the snapshot is checked, and while the file is stored.
    for change_at in [1, 2] {
        checkout.write("large.log", large_text());
        let path = checkout.full("large.log");
        let mut reads = 0;
        read_hook::set(move |file| {
            reads += usize::from(file == Path::new("large.log"));
            if reads == change_at && file == Path::new("large.log") {
                fs::write(&path, large_text() + "changed").unwrap();
            }
        });
        let error = commit_chosen(&checkout.path(), snapshot.clone(), &["large.log"]);
        read_hook::clear();
        assert_eq!(error.unwrap_err().kind, GitErrorKind::Conflict);
        assert_eq!(checkout.repo().head().unwrap().target(), Some(head));
        assert_eq!(fs::read(checkout.full(".git/index")).unwrap(), index);
        // Only the file the person chose can have been stored.
        let changed = Oid::hash_file(ObjectType::Blob, checkout.full("large.log")).unwrap();
        let added = object_ids(&checkout)
            .difference(&before)
            .copied()
            .collect::<Vec<_>>();
        assert!(added.is_empty() || (change_at == 2 && added == [changed]));
        assert!(!checkout.full(".git/index.lock").exists());
        assert!(!checkout.full(".git/HEAD.lock").exists());
    }
    checkout.write("large.log", large_text());
    commit_chosen(&checkout.path(), snapshot.clone(), &["large.log"]).unwrap();
}

#[test]
fn no_reference_moves_to_an_object_that_is_only_in_memory() {
    let checkout = Checkout::new();
    checkout.write("a.txt", "one\n");
    let parent = checkout.commit();
    let path = checkout.path();
    let trees = |commit: Oid| {
        let commit = checkout.repo().find_commit(commit).ok().map(|commit| {
            let parent = commit.parent(0).ok().map(|parent| parent.tree_id());
            (parent, commit.tree_id())
        });
        commit.unwrap_or((None, Oid::ZERO_SHA1))
    };
    let is_stored = |commit| {
        let (parent, tree) = trees(commit);
        require_stored_tree(&path, parent, tree).is_ok()
    };
    assert!(is_stored(parent));

    let commit_in = |repo: &Repository, blob: Oid| {
        let mut builder = repo.treebuilder(None).unwrap();
        builder.insert("a.txt", blob, 0o100644).unwrap();
        let tree = repo.find_tree(builder.write().unwrap()).unwrap();
        let parent = repo.find_commit(parent).unwrap();
        let signature = repo.signature().unwrap();
        repo.commit(None, &signature, &signature, "two", &tree, &[&parent])
            .unwrap()
    };
    // Content that is not what its id says is noticed before the commit exists.
    let expected = Oid::hash_object(ObjectType::Blob, b"expected").unwrap();
    let mixed_up = KeptComparison {
        contents: HashMap::from([(expected, b"other".to_vec().into())]),
        ..KeptComparison::default()
    };
    let mut index = Index::new().unwrap();
    index
        .add(&index_entry(b"a.txt", 0o100644, expected))
        .unwrap();
    let mut files = ComparedFiles {
        repo: &checkout.repo(),
        index: &index,
        kept: &mixed_up,
        checkout: None,
    };
    let error = files.store(Path::new("a.txt")).unwrap_err();
    assert_eq!(error.kind, GitErrorKind::Conflict);

    let objects = ComparisonObjects::open(&path).unwrap();
    let blob = objects.add(ObjectType::Blob, b"two\n").unwrap();
    let commit = commit_in(objects.repo(), blob);
    assert!(!is_stored(commit));

    // The commit and its tree are stored, and only the file is missing.
    let repo = checkout.repo();
    let blob = repo.blob(b"three\n").unwrap();
    let commit = commit_in(&repo, blob);
    assert!(is_stored(commit));
    let name = blob.to_string();
    let file = repo
        .path()
        .join("objects")
        .join(&name[..2])
        .join(&name[2..]);
    fs::remove_file(file).unwrap();
    assert!(!is_stored(commit));
}

#[test]
fn staging_after_a_comparison_stores_the_files() {
    let checkout = Checkout::new();
    let path = checkout.path();
    checkout.write("a.txt", "one\n");
    checkout.commit();
    checkout.write("a.txt", "two\n");
    checkout.write("large.log", large_text());
    git_workspace_comparison(path.clone(), None).unwrap();
    git_stage(path.clone(), None).unwrap();
    git_commit(path.clone(), "staged".into()).unwrap();
    let head = checkout.repo().head().unwrap().target().unwrap();
    assert_eq!(commit_objects(&path, head).len(), 4);
}

#[test]
fn a_branch_does_not_move_to_a_commit_with_a_missing_file() {
    let checkout = Checkout::new();
    checkout.write("a.txt", "one\n");
    let head = checkout.commit();
    checkout.write("a.txt", "two\n");
    let snapshot = git_workspace_comparison(checkout.path(), None).unwrap();
    let name = Oid::hash_object(ObjectType::Blob, b"two\n")
        .unwrap()
        .to_string();
    let object = checkout
        .full(".git/objects")
        .join(&name[..2])
        .join(&name[2..]);
    // The object goes after the file was stored and before it is checked.
    read_hook::set(move |path| {
        if path == Path::new(".git") {
            fs::remove_file(&object).unwrap();
        }
    });
    let result = commit_chosen(&checkout.path(), snapshot, &["a.txt"]);
    read_hook::clear();
    assert!(result.is_err());
    assert_eq!(checkout.repo().head().unwrap().target(), Some(head));
}

#[test]
fn one_copy_of_the_index_serves_a_commit() {
    let checkout = Checkout::new();
    checkout.write("a.txt", "one\n");
    checkout.commit();
    // These two take all the room there is, so that no other file is held.
    for name in ["a1.bin", "a2.bin"] {
        checkout.write(name, vec![name.as_bytes()[1]; PRODUCTION.file as usize]);
    }
    let files = (0..100).map(|file| format!("new{file}.txt"));
    let files = files.collect::<Vec<_>>();
    for file in &files {
        checkout.write(file, file);
    }
    let snapshot = git_workspace_comparison(checkout.path(), None).unwrap();
    let copies = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = copies.clone();
    read_hook::set(move |path| {
        if path == Path::new(".git/index") {
            counter.set(counter.get() + 1);
        }
    });
    let chosen = files.iter().map(String::as_str).collect::<Vec<_>>();
    let commit = commit_chosen(&checkout.path(), snapshot, &chosen);
    read_hook::clear();
    let commit = commit.unwrap();
    // One for the comparison that checks the snapshot, one for all the files.
    assert_eq!(copies.get(), 2);
    let repo = checkout.repo();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    for file in &files {
        let stored = tree.get_path(Path::new(file)).unwrap().id();
        assert_eq!(repo.find_blob(stored).unwrap().content(), file.as_bytes());
    }
}
