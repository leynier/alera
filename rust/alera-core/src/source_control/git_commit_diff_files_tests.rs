use std::path::Path;

use git2::{IndexEntry, IndexTime, Oid, Repository, Signature};

use super::super::git_diff_render::{LOADED_DELTAS, MAX_DIFF_PATCH_BYTES};
use super::super::{commit_diff_file_for_path, diff_for_commit_range};
use super::*;

const FILE: u32 = 0o100644;
const EXECUTABLE: u32 = 0o100755;
const SYMLINK: u32 = 0o120000;
const GITLINK: u32 = 0o160000;

type Entry<'a> = (&'a [u8], u32, &'a [u8]);

fn fixture() -> (tempfile::TempDir, Repository) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repository::init(dir.path()).unwrap();
    (dir, repo)
}

/// Writes trees without a checkout, so names a file system refuses also work.
fn commit(repo: &Repository, entries: &[Entry<'_>], parents: &[Oid]) -> Oid {
    let mut index = repo.index().unwrap();
    index.clear().unwrap();
    for (path, mode, content) in entries {
        let id = if *mode == GITLINK {
            Oid::from_bytes(content).unwrap()
        } else {
            repo.blob(content).unwrap()
        };
        index
            .add(&IndexEntry {
                ctime: IndexTime::new(0, 0),
                mtime: IndexTime::new(0, 0),
                dev: 0,
                ino: 0,
                mode: *mode,
                uid: 0,
                gid: 0,
                file_size: 0,
                id,
                flags: 0,
                flags_extended: 0,
                path: path.to_vec(),
            })
            .unwrap();
    }
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parents = parents
        .iter()
        .map(|id| repo.find_commit(*id).unwrap())
        .collect::<Vec<_>>();
    let author = Signature::now("Test", "test@example.com").unwrap();
    repo.commit(
        None,
        &author,
        &author,
        "test",
        &tree,
        &parents.iter().collect::<Vec<_>>(),
    )
    .unwrap()
}

/// The previous algorithm: search and print the whole diff again for each file.
fn whole_diff_per_file(
    repo: &Repository,
    paths: &GitPathContext,
    diff: &mut Diff<'_>,
) -> Result<GitDiffResult, GitError> {
    let mut files = Vec::new();
    let mut total_bytes = 0usize;
    let mut truncated = false;
    for selection in commit_diff_selections(diff)? {
        let Some(file) = commit_diff_file_for_path(
            repo,
            paths,
            diff,
            &selection.path,
            selection.old_path.as_deref(),
        )?
        else {
            continue;
        };
        if append_combined_diff_file(&mut files, &mut total_bytes, &mut truncated, file) {
            break;
        }
    }
    Ok(GitDiffResult { files, truncated })
}

fn render(repo: &Repository, from: Option<Oid>, to: Oid) -> GitDiffResult {
    let root = repo.workdir().unwrap().to_str().unwrap().to_string();
    let workspace = |folder: &str| GitPathContext::new(repo, &format!("{root}{folder}")).unwrap();
    std::fs::create_dir_all(Path::new(&root).join("pkg/app")).unwrap();
    let mut results = ["pkg/app", ""].map(|folder| {
        let paths = workspace(folder);
        let mut diff = diff_for_commit_range(repo, from, to, &[]).unwrap();
        let expected = whole_diff_per_file(repo, &paths, &mut diff).unwrap();
        let diff = diff_for_commit_range(repo, from, to, &[]).unwrap();
        let actual = commit_diff_files(&paths, &diff).unwrap();
        assert_eq!(
            serde_json::to_value(&actual).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
        Some(actual)
    });
    results[1].take().unwrap()
}

fn numbered(lines: usize, seed: usize) -> Vec<u8> {
    (0..lines)
        .map(|line| format!("line {line} of {seed}\n"))
        .collect::<String>()
        .into_bytes()
}

#[test]
fn each_file_matches_the_whole_diff_rendering() {
    let (_dir, repo) = fixture();
    let bodies = (0..8).map(|seed| numbered(40, seed)).collect::<Vec<_>>();
    let edited = [&bodies[1][..], b"edited\n"].concat();
    let binary = (0..=255u8).cycle().take(2000).collect::<Vec<_>>();
    let base: Vec<Entry<'_>> = vec![
        (b"bin.dat", FILE, &binary),
        (b"copy-source", FILE, &bodies[2]),
        (b"crlf.txt", FILE, b"one\r\ntwo\r\n"),
        (b"deleted.txt", FILE, &bodies[3]),
        (b"empty", FILE, b""),
        (b"latin.txt", FILE, b"caf\xe9\n"),
        (b"link", SYMLINK, b"empty"),
        (b"mod", GITLINK, &[1; 20]),
        (b"mode.sh", FILE, b"#!/bin/sh\n"),
        (b"nonl", FILE, b"a\nb"),
        (b"pkg/app/moved.txt", FILE, &bodies[0]),
        (b"plain-to-link", FILE, &bodies[4]),
        (b"renamed.txt", FILE, &bodies[1]),
        (b"bad\xfe.txt", FILE, b"first\n"),
        (b"bad\xff.txt", FILE, b"second\n"),
    ];
    let next: Vec<Entry<'_>> = vec![
        (b"bin.dat", FILE, &binary[1..]),
        (b"copy-source", FILE, &edited),
        (b"copied.txt", FILE, &bodies[2]),
        (b"crlf.txt", FILE, b"one\r\n2\n"),
        (b"empty", FILE, b"now text"),
        (b"empty-new", FILE, b""),
        (b"latin.txt", FILE, b"caf\xe9!\n\xff\xfe"),
        (b"link", FILE, b"was a link\n"),
        (b"mod", GITLINK, &[2; 20]),
        (b"mode.sh", EXECUTABLE, b"#!/bin/sh\n"),
        (b"new\nline \xc3\xb1.txt", FILE, b"x\n"),
        (b"nonl", FILE, b"a\nc"),
        (b"pkg/moved.txt", FILE, &bodies[0]),
        (b"plain-to-link", SYMLINK, b"target"),
        (b"renamed to.txt", FILE, &edited),
        (b"with \"quotes\"", FILE, b"y\n"),
        (b"bad\xfe.txt", FILE, b"first edit\n"),
        (b"bad\xff.txt", FILE, b"second edit\n"),
    ];
    let root = commit(&repo, &base, &[]);
    let other = commit(&repo, &next, &[root]);
    let merge = commit(&repo, &next[4..], &[root, other]);

    assert_eq!(render(&repo, None, root).files.len(), base.len());
    let changed = render(&repo, Some(root), other);
    assert!(!changed.truncated);
    for status in [
        GitChangeStatus::Added,
        GitChangeStatus::Copied,
        GitChangeStatus::Deleted,
        GitChangeStatus::Modified,
        GitChangeStatus::Renamed,
    ] {
        assert!(changed.files.iter().any(|file| file.status == status));
    }
    render(&repo, Some(other), root);
    render(&repo, Some(root), merge);
    render(&repo, Some(other), merge);
    assert!(render(&repo, Some(other), other).files.is_empty());
}

#[test]
fn type_change_beside_a_rename_matches_the_whole_diff_rendering() {
    let (_dir, repo) = fixture();
    let body = numbered(40, 1);
    let root = commit(&repo, &[(b"m.txt", FILE, &body)], &[]);
    for renamed in [b"a.txt", b"z.txt"] {
        let next = commit(
            &repo,
            &[(b"m.txt", SYMLINK, b"target"), (renamed, FILE, &body)],
            &[root],
        );
        assert_eq!(render(&repo, Some(root), next).files.len(), 2);
    }
}

#[test]
fn size_and_line_limits_match_the_whole_diff_rendering() {
    let (_dir, repo) = fixture();
    let root = commit(&repo, &[(b"seed", FILE, b"s\n")], &[]);
    let after = |entries: &[Entry<'_>]| {
        let next = commit(&repo, entries, &[root]);
        render(&repo, Some(root), next)
    };
    let mut seen = [false; 2];
    for size in MAX_DIFF_PATCH_BYTES - 125..MAX_DIFF_PATCH_BYTES - 85 {
        let one_line = [vec![b'x'; size], b"\n".to_vec()].concat();
        let accented = ["\u{e9}".repeat(size / 2).as_bytes(), b"\n"].concat();
        let result = after(&[(b"a", FILE, &one_line), (b"b", FILE, b"small\n")]);
        seen[usize::from(result.files[0].truncated)] = true;
        after(&[(b"a", FILE, &accented), (b"b", FILE, b"small\n")]);
    }
    assert_eq!(seen, [true, true]);

    let mut seen = [false; 2];
    for lines in 4990..5003 {
        let short = b"x\n".repeat(lines);
        let result = after(&[(b"a", FILE, &short), (b"b", FILE, b"small\n")]);
        assert_eq!(result.files.len(), 3);
        seen[usize::from(result.files[0].line_preview_truncated)] = true;
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn a_commit_loads_each_changed_file_once_and_stops_at_the_size_limit() {
    let (_dir, repo) = fixture();
    let loads = |files: usize, content: &[u8]| {
        let names = (0..files)
            .map(|index| format!("file-{index:03}"))
            .collect::<Vec<_>>();
        let entries = names
            .iter()
            .map(|name| (name.as_bytes(), FILE, content))
            .collect::<Vec<_>>();
        let id = commit(&repo, &entries, &[]);
        let path = repo.workdir().unwrap().to_str().unwrap().to_string();
        LOADED_DELTAS.with(|count| count.set(0));
        let result = super::super::git_commit_diff(path, id.to_string(), None, None, None).unwrap();
        (LOADED_DELTAS.with(|count| count.get()), result.files.len())
    };
    assert_eq!(loads(20, b"small\n"), (20, 20));
    assert_eq!(loads(200, b"small\n"), (200, 200));
    assert_eq!(loads(200, &[b'x'; 100 * 1024]), (6, 6));
}
