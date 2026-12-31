use std::fs;
use std::path::Path;

use super::super::{
    append_combined_diff_file, git_diff_all, git_status, git_submodule_worktree_status, open_repo,
    GitDiffResult,
};
use super::*;
use crate::child_process::windowless_command;

#[path = "git_folder_replacement_tests.rs"]
mod git_folder_replacement_tests;
#[path = "git_nested_repository_tests.rs"]
mod git_nested_repository_tests;

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn empty() -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture
    }

    fn with_files(count: usize) -> Self {
        let fixture = Self::empty();
        for index in 0..count {
            fixture.write(&format!("src/f{index:03}.txt"), text(20, index));
        }
        fixture.commit_all();
        fixture
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn path(&self) -> String {
        self.root().to_string_lossy().to_string()
    }

    fn write(&self, path: &str, content: impl AsRef<[u8]>) {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn remove(&self, path: &str) {
        fs::remove_file(self.root().join(path)).unwrap();
    }

    fn commit_all(&self) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "commit"]);
    }

    fn git(&self, args: &[&str]) {
        assert!(self.try_git(args), "git {args:?} failed");
    }

    fn try_git(&self, args: &[&str]) -> bool {
        let mut command = windowless_command("git");
        command
            .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
            .args(["-c", "protocol.file.allow=always"])
            .args(args)
            .current_dir(self.root())
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com");
        command.output().unwrap().status.success()
    }
}

fn text(lines: usize, seed: usize) -> String {
    (0..lines)
        .map(|line| {
            format!(
                "line {line} {} of {seed}\n",
                (line * 7919 + seed * 31) % 1009
            )
        })
        .collect()
}

/// The combined diff as it was before the scans were shared: every file asks
/// `diff_file_for_area`, which reads the whole repository again.
fn combined_diff_file_by_file(path: &str) -> Result<GitDiffResult, GitError> {
    let repo = open_repo(path)?;
    let paths = GitPathContext::new(&repo, path)?;
    let mut requests = Vec::new();
    for entry in git_status(path.to_string())?.entries {
        let Some(submodule) = &entry.submodule else {
            requests.push((entry.path, entry.area));
            continue;
        };
        if submodule.commit_changed {
            requests.push((entry.path.clone(), entry.area));
        }
        if entry.area == GitChangeArea::Unstaged
            && submodule.inspectable
            && (submodule.tracked_changes || submodule.untracked_changes)
        {
            let inner = git_submodule_worktree_status(path.to_string(), entry.path.clone())?;
            requests.extend(
                inner
                    .entries
                    .into_iter()
                    .map(|inner| (format!("{}/{}", entry.path, inner.path), inner.area)),
            );
        }
    }
    let mut files = Vec::new();
    let mut total_bytes = 0;
    let mut truncated = false;
    for (file_path, area) in requests {
        if let Some(file) = diff_file_for_area(&repo, &paths, &file_path, area)? {
            if append_combined_diff_file(&mut files, &mut total_bytes, &mut truncated, file) {
                break;
            }
        }
    }
    Ok(GitDiffResult { files, truncated })
}

/// Compares every field of both results and returns the combined diff.
fn assert_unchanged(path: &str) -> GitDiffResult {
    let expected = combined_diff_file_by_file(path).unwrap();
    let actual = git_diff_all(path.to_string(), None).unwrap();
    assert_eq!(
        serde_json::to_value(&actual).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    actual
}

fn summary(result: &GitDiffResult) -> Vec<(&str, GitChangeArea, GitChangeStatus)> {
    result
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.area, file.status))
        .collect()
}

#[test]
fn repository_scans_do_not_grow_with_the_number_of_changed_files() {
    for changed in [2, 40] {
        let fixture = Fixture::with_files(changed * 2);
        for index in 0..changed {
            fixture.write(&format!("src/f{index:03}.txt"), text(21, index));
        }
        fixture.git(&["add", "-A"]);
        for index in changed..changed * 2 {
            fixture.write(&format!("src/f{index:03}.txt"), text(21, index));
            fixture.write(&format!("new/f{index:03}.txt"), "new\n");
        }

        REPOSITORY_SCANS.set(0);
        let result = git_diff_all(fixture.path(), None).unwrap();

        assert_eq!(result.files.len(), changed * 3);
        // The submodule list, the unstaged diff and the staged diff.
        assert_eq!(REPOSITORY_SCANS.get(), 3, "{changed} files per area");
    }
}

#[test]
fn combined_diff_keeps_files_that_changed_in_both_areas() {
    let fixture = Fixture::with_files(8);
    fixture.write("src/f000.txt", text(21, 0));
    fixture.write("src/f001.txt", text(21, 1));
    fixture.write("src/f002.txt", text(21, 2));
    fixture.write("added.txt", "added\n");
    fixture.git(&["add", "-A"]);
    fixture.write("src/f000.txt", text(22, 0));
    fixture.remove("src/f001.txt");
    fixture.write("src/f002.txt", text(20, 2));
    fixture.remove("added.txt");
    fixture.git(&["rm", "-q", "--cached", "src/f003.txt"]);
    fixture.remove("src/f004.txt");
    fixture.write("folder/deep/new.txt", "new\n");
    fixture.write("folder/other.txt", "");

    let result = assert_unchanged(&fixture.path());

    use GitChangeArea::{Staged, Unstaged, Untracked};
    use GitChangeStatus::{Added, Deleted, Modified};
    assert_eq!(
        summary(&result),
        [
            ("folder/deep/new.txt", Untracked, GitChangeStatus::Untracked),
            ("folder/other.txt", Untracked, GitChangeStatus::Untracked),
            ("src/f003.txt", Untracked, GitChangeStatus::Untracked),
            ("added.txt", Unstaged, Deleted),
            ("src/f000.txt", Unstaged, Modified),
            ("src/f001.txt", Unstaged, Deleted),
            ("src/f002.txt", Unstaged, Modified),
            ("src/f004.txt", Unstaged, Deleted),
            ("added.txt", Staged, Added),
            ("src/f000.txt", Staged, Modified),
            ("src/f001.txt", Staged, Modified),
            ("src/f002.txt", Staged, Modified),
            ("src/f003.txt", Staged, Deleted),
        ]
    );
}

#[test]
fn combined_diff_keeps_renames_copies_and_replaced_paths() {
    let fixture = Fixture::with_files(12);
    let rename = |from: &str, to: &str| fixture.git(&["mv", from, to]);
    rename("src/f000.txt", "moved.txt");
    rename("src/f001.txt", "moved and edited.txt");
    fixture.write("moved and edited.txt", text(22, 1));
    // One source, two targets.
    rename("src/f002.txt", "first.txt");
    fixture.write("second.txt", text(20, 2));
    // A copy of a file that changed too.
    fixture.write("copy.txt", text(20, 3));
    fixture.write("src/f003.txt", text(21, 3));
    // The old name of a rename is taken again.
    rename("src/f004.txt", "taken.txt");
    fixture.write("src/f004.txt", "short\n");
    // A file becomes a folder that holds the same text.
    fixture.remove("src/f005.txt");
    fixture.write("src/f005.txt/inner.txt", text(20, 5));
    fixture.git(&["add", "-A"]);
    // Renamed on disk only.
    fs::rename(
        fixture.root().join("src/f006.txt"),
        fixture.root().join("disk.txt"),
    )
    .unwrap();
    fixture.write("moved.txt", text(23, 0));

    let result = assert_unchanged(&fixture.path());

    let statuses = summary(&result);
    assert!(statuses.contains(&("moved.txt", GitChangeArea::Staged, GitChangeStatus::Renamed)));
    assert!(statuses.contains(&("copy.txt", GitChangeArea::Staged, GitChangeStatus::Copied)));
}

#[cfg(unix)]
#[test]
fn a_staged_link_in_the_place_of_a_file_is_shown_once() {
    use GitChangeArea::Staged;
    use GitChangeStatus::{Added, Modified, Renamed};
    let link = |fixture: &Fixture, target: &str| {
        let place = fixture.root().join("m.txt");
        std::os::unix::fs::symlink(target, place).unwrap();
        fixture.git(&["add", "-A"]);
    };
    for new_name in ["a.txt", "z.txt"] {
        let fixture = Fixture::empty();
        fixture.write("m.txt", text(20, 0));
        fixture.commit_all();
        fixture.git(&["mv", "m.txt", new_name]);
        link(&fixture, new_name);

        let result = assert_unchanged(&fixture.path());

        let mut expected = [(new_name, Staged, Renamed), ("m.txt", Staged, Added)];
        expected.sort_by_key(|(path, ..)| *path);
        assert_eq!(summary(&result), expected);
        let shown = result.files.iter().find(|file| file.path == "m.txt");
        let shown = shown.unwrap();
        assert_eq!(shown.removed, Some(0));
        let target = format!("+{new_name}");
        assert!(shown.lines.iter().any(|line| line.text == target));
    }

    let fixture = Fixture::empty();
    fixture.write("m.txt", text(20, 0));
    fixture.commit_all();
    fixture.remove("m.txt");
    link(&fixture, "elsewhere");
    let result = assert_unchanged(&fixture.path());
    assert_eq!(summary(&result), [("m.txt", Staged, Modified)]);
    let shown = &result.files[0];
    assert_eq!(shown.removed, Some(20));
    assert!(shown.lines.iter().any(|line| line.text == "+elsewhere"));
}

#[test]
fn combined_diff_keeps_conflicts() {
    let fixture = Fixture::with_files(6);
    fixture.git(&["switch", "-q", "-c", "side"]);
    fixture.write("src/f000.txt", "side\n");
    fixture.write("src/f001.txt", "side\n");
    fixture.remove("src/f002.txt");
    fixture.write("both.txt", "side\n");
    fixture.write("clean.txt", "side\n");
    fixture.commit_all();
    fixture.git(&["switch", "-q", "main"]);
    fixture.write("src/f000.txt", "main\n");
    fixture.remove("src/f001.txt");
    fixture.write("src/f002.txt", "main\n");
    fixture.write("both.txt", "main\n");
    fixture.commit_all();
    assert!(!fixture.try_git(&["merge", "-q", "side"]));
    fixture.write("src/f003.txt", "edited\n");

    let result = assert_unchanged(&fixture.path());

    assert!(summary(&result).contains(&(
        "clean.txt",
        GitChangeArea::Staged,
        GitChangeStatus::Added
    )));
}

#[test]
fn combined_diff_keeps_unborn_branches_and_ignored_tracked_files() {
    let fixture = Fixture::empty();
    fixture.write("a.txt", "a\n");
    fixture.write("b.txt", "b\n");
    fixture.git(&["add", "a.txt"]);
    fixture.write("a.txt", "a\nagain\n");
    assert_eq!(assert_unchanged(&fixture.path()).files.len(), 3);

    fixture.write(".gitignore", "*.log\n");
    fixture.write("tracked.log", "one\n");
    fixture.write("ignored.log", "one\n");
    fixture.git(&["add", "-f", "tracked.log"]);
    fixture.commit_all();
    fixture.write("tracked.log", "two\n");
    fixture.write("ignored.log", "two\n");
    let result = assert_unchanged(&fixture.path());
    assert_eq!(
        summary(&result),
        [(
            "tracked.log",
            GitChangeArea::Unstaged,
            GitChangeStatus::Modified
        )]
    );
}

#[test]
fn combined_diff_keeps_folder_scope() {
    let fixture = Fixture::empty();
    fixture.write("app/in.txt", text(20, 1));
    fixture.write("app/stay.txt", text(20, 2));
    fixture.write("lib/out.txt", text(20, 3));
    fixture.commit_all();
    fixture.git(&["mv", "app/in.txt", "lib/in.txt"]);
    fixture.git(&["mv", "lib/out.txt", "app/out.txt"]);
    fixture.write("app/stay.txt", text(21, 2));
    fixture.write("app/new.txt", "new\n");
    fixture.write("lib/new.txt", "new\n");

    let app = fixture.root().join("app").to_string_lossy().to_string();
    let result = assert_unchanged(&app);

    assert!(!result.files.is_empty());
    assert!(result.files.iter().all(|file| file.path != "lib/new.txt"));
}

#[test]
fn combined_diff_keeps_submodule_entries_beside_files() {
    let child = Fixture::with_files(3);
    let fixture = Fixture::with_files(3);
    let source = child.path();
    for name in ["mod", "module", "gone"] {
        fixture.git(&["submodule", "add", "-q", source.as_str(), name]);
    }
    fixture.commit_all();
    fixture.write("mod/src/f000.txt", "inner edit\n");
    fixture.write("mod/new.txt", "inner new\n");
    fixture.git(&["rm", "-q", "-f", "gone"]);
    fixture.write("gone", "now a file\n");
    fixture.write("module.txt", "not in a submodule\n");
    fixture.write("src/f000.txt", "outer edit\n");
    fixture.git(&["add", "src/f000.txt"]);

    let result = assert_unchanged(&fixture.path());

    for path in ["mod/src/f000.txt", "mod/new.txt", "module.txt"] {
        assert!(result.files.iter().any(|file| file.path == path), "{path}");
    }
}

#[test]
fn combined_diff_keeps_both_limits() {
    const LIMIT: usize = 512 * 1024;
    for lines in [4994, 4995, 4996, 5000, 5001] {
        let fixture = Fixture::with_files(2);
        fixture.write("many.txt", "x\n");
        fixture.commit_all();
        fixture.write("many.txt", "y\n".repeat(lines));
        assert_unchanged(&fixture.path());
        fixture.git(&["add", "-A"]);
        assert_unchanged(&fixture.path());
    }
    // The second file ends just before, at and after the shared byte limit.
    for bytes in (LIMIT / 2 - 200..LIMIT / 2 + 60).step_by(20) {
        let fixture = Fixture::with_files(3);
        fixture.write("src/f000.txt", format!("{}\n", "a".repeat(LIMIT / 2)));
        fixture.write("src/f001.txt", format!("{}\n", "é".repeat(bytes / 2)));
        fixture.write("src/f002.txt", text(21, 2));
        assert_unchanged(&fixture.path());
    }
}

#[test]
fn file_that_changes_after_the_scan_is_read_again() {
    type Edit = fn(&Fixture);
    let edits: [(&str, Edit); 6] = [
        ("vanished", |fixture| fixture.remove("src/f001.txt")),
        ("edited again", |fixture| {
            fixture.write("src/f001.txt", text(25, 1))
        }),
        ("reverted", |fixture| {
            fixture.write("src/f001.txt", text(20, 1))
        }),
        ("replaced by a folder", |fixture| {
            fixture.remove("src/f001.txt");
            fixture.write("src/f001.txt/inner.txt", "inner\n");
        }),
        ("staged", |fixture| fixture.git(&["add", "src/f001.txt"])),
        ("came back", |fixture| {
            fixture.write("src/f002.txt", text(24, 2))
        }),
    ];
    for (name, edit) in edits {
        let fixture = Fixture::with_files(4);
        fixture.write("src/f000.txt", text(21, 0));
        fixture.write("src/f001.txt", text(21, 1));
        fixture.remove("src/f002.txt");
        let path = fixture.path();
        let repo = open_repo(&path).unwrap();
        let paths = GitPathContext::new(&repo, &path).unwrap();
        let mut changes = WorktreeChanges::default();
        let area = GitChangeArea::Unstaged;
        changes
            .diff_file(&repo, &paths, "src/f000.txt", area)
            .unwrap()
            .unwrap();

        edit(&fixture);

        for file in ["src/f000.txt", "src/f001.txt", "src/f002.txt"] {
            let actual = changes.diff_file(&repo, &paths, file, area).unwrap();
            let expected = diff_file_for_area(&repo, &paths, file, area).unwrap();
            assert_eq!(
                serde_json::to_value(&actual).unwrap(),
                serde_json::to_value(&expected).unwrap(),
                "{name}: {file}"
            );
        }
    }
}

#[cfg(unix)]
#[test]
fn combined_diff_keeps_modes_links_and_unusual_names() {
    use std::os::unix::fs::{symlink, PermissionsExt};

    let names = [
        "with space.txt",
        " lead",
        "quo\"te.txt",
        "tab\t.txt",
        "ñandú-日本.txt",
        "back\\slash.txt",
        "*glob?[x]",
        ":(top)x",
        "-dash",
    ];
    let fixture = Fixture::with_files(4);
    for (index, name) in names.iter().enumerate() {
        fixture.write(name, text(5, index));
    }
    fixture.write("data.bin", [0u8, 1, 2, 3]);
    fixture.write("crlf.txt", "one\r\ntwo\r\n");
    fixture.write("latin.txt", b"caf\xe9\n");
    fixture.commit_all();
    for (index, name) in names.iter().enumerate() {
        fixture.write(name, text(6, index));
    }
    fixture.write("data.bin", [0u8, 9, 9]);
    fixture.write("crlf.txt", "one\r\n2\r\n");
    fixture.write("latin.txt", b"caf\xe9 \xff");
    let mode = fs::Permissions::from_mode(0o755);
    fs::set_permissions(fixture.root().join("src/f000.txt"), mode).unwrap();
    fixture.remove("src/f001.txt");
    symlink("f000.txt", fixture.root().join("src/f001.txt")).unwrap();

    let unstaged = assert_unchanged(&fixture.path());
    assert!(unstaged.files.iter().any(|file| file.is_binary));
    fixture.git(&["add", "-A"]);
    let staged = assert_unchanged(&fixture.path());
    assert_eq!(staged.files.len(), unstaged.files.len());
}
