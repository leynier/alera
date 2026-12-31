//! What a commit made in Alera shares with one made by `git commit`: filters,
//! hooks and signatures.

use std::os::unix::fs::PermissionsExt;

use git2::Oid;

use super::super::{
    git_commit, git_commit_amend, git_commit_selected, git_stage, git_status,
    git_workspace_comparison, GitChangeArea,
};
use super::*;
use crate::child_process::windowless_command;

struct Checkout {
    root: tempfile::TempDir,
}

impl Checkout {
    fn new() -> Self {
        let checkout = Self {
            root: tempfile::tempdir().unwrap(),
        };
        checkout.git(&["init", "-q", "-b", "main"]);
        for (name, value) in [
            ("user.name", "Test"),
            ("user.email", "test@example.com"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
            ("core.hooksPath", ".git/hooks"),
        ] {
            checkout.git(&["config", name, value]);
        }
        checkout
    }

    /// One committed file, and a filter that stores `*.big` in upper case.
    fn with_filter() -> Self {
        let checkout = Self::new();
        checkout.git(&["config", "filter.upper.clean", "tr a-z A-Z"]);
        checkout.git(&["config", "filter.upper.smudge", "tr A-Z a-z"]);
        checkout.git(&["config", "filter.upper.required", "true"]);
        checkout.write(".gitattributes", "*.big filter=upper\n");
        checkout.write("a.txt", "one\n");
        git_stage(checkout.path(), None).unwrap();
        git_commit(checkout.path(), "first".into()).unwrap();
        checkout
    }

    fn path(&self) -> String {
        self.root.path().to_string_lossy().into_owned()
    }

    fn full(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn write(&self, name: &str, content: &str) {
        fs::write(self.full(name), content).unwrap();
    }

    fn hook(&self, name: &str, script: &str) {
        fs::create_dir_all(self.full(".git/hooks")).unwrap();
        let hook = self.full(".git/hooks").join(name);
        fs::write(&hook, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(hook, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let output = windowless_command("git")
            .args(args)
            .current_dir(self.root.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    fn commit_selected(&self, files: &[&str]) -> Result<String, GitError> {
        let snapshot = git_workspace_comparison(self.path(), None).unwrap();
        let files = files.iter().map(|file| file.to_string()).collect();
        git_commit_selected(self.path(), snapshot, files, "chosen".into())
    }

    /// The changes a person sees, which include a file that libgit2 takes for
    /// changed because its stored form is not what is on the disk.
    fn status(&self) -> Vec<(String, GitChangeArea)> {
        let status = git_status(self.path()).unwrap();
        let entries = status.entries.into_iter();
        entries.map(|entry| (entry.path, entry.area)).collect()
    }

    fn assert_nothing_left_behind(&self) {
        let left = fs::read_dir(self.full(".git")).unwrap().filter(|file| {
            let name = file.as_ref().unwrap().file_name();
            let name = name.to_string_lossy();
            name.starts_with("alera-") || name.ends_with(".lock")
        });
        assert_eq!(left.count(), 0);
    }
}

#[test]
fn a_filtered_file_is_stored_as_its_filter_says() {
    let checkout = Checkout::with_filter();
    checkout.write("staged.big", "staged\n");
    git_stage(checkout.path(), None).unwrap();
    assert_eq!(checkout.git(&["show", ":staged.big"]), "STAGED");
    assert_eq!(
        checkout.status(),
        [("staged.big".to_string(), GitChangeArea::Staged)]
    );
    git_commit(checkout.path(), "staged".into()).unwrap();
    assert_eq!(checkout.git(&["show", "HEAD:staged.big"]), "STAGED");

    checkout.write("chosen.big", "chosen\n");
    checkout.write("staged.big", "changed\n");
    checkout.write("left.big", "left\n");
    checkout
        .commit_selected(&["chosen.big", "staged.big"])
        .unwrap();
    assert_eq!(checkout.git(&["show", "HEAD:chosen.big"]), "CHOSEN");
    assert_eq!(checkout.git(&["show", "HEAD:staged.big"]), "CHANGED");
    assert_eq!(
        checkout.status(),
        [("left.big".to_string(), GitChangeArea::Untracked)]
    );
    assert_eq!(checkout.git(&["status", "--porcelain"]), "?? left.big");
    checkout.assert_nothing_left_behind();
}

#[test]
fn a_filter_that_fails_changes_nothing() {
    let checkout = Checkout::with_filter();
    let head = checkout.git(&["rev-parse", "HEAD"]);
    let index = fs::read(checkout.full(".git/index")).unwrap();
    checkout.write("new.big", "new\n");
    checkout.write("a.txt", "two\n");
    // As when Git LFS is asked for and not installed.
    for clean in ["exit 1", "alera-missing-program"] {
        checkout.git(&["config", "filter.upper.clean", clean]);
        for result in [
            git_stage(checkout.path(), None),
            checkout.commit_selected(&["new.big", "a.txt"]).map(drop),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.kind, GitErrorKind::GitCli);
            assert!(error.context.contains("new.big"), "{}", error.context);
        }
        assert_eq!(fs::read(checkout.full(".git/index")).unwrap(), index);
        assert_eq!(checkout.git(&["rev-parse", "HEAD"]), head);
        checkout.assert_nothing_left_behind();
    }
}

#[test]
fn hooks_run_for_every_commit() {
    let checkout = Checkout::with_filter();
    let log = checkout.full(".git/hook.log");
    for hook in ["pre-commit", "commit-msg", "post-commit"] {
        checkout.hook(hook, &format!("echo {hook} >> \"{}\"", log.display()));
    }
    checkout.hook("prepare-commit-msg", "echo 'From-Hook: yes' >> \"$1\"");
    let all = "pre-commit\ncommit-msg\npost-commit\n";
    let logged = || {
        let logged = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(&log);
        logged
    };

    checkout.write("a.txt", "two\n");
    checkout.commit_selected(&["a.txt"]).unwrap();
    assert_eq!(logged(), all);
    assert_eq!(
        checkout.git(&["log", "-1", "--format=%B"]),
        "chosen\nFrom-Hook: yes"
    );
    checkout.write("a.txt", "three\n");
    git_stage(checkout.path(), None).unwrap();
    git_commit(checkout.path(), "# staged".into()).unwrap();
    assert_eq!(logged(), all);
    assert_eq!(
        checkout.git(&["log", "-1", "--format=%s"]),
        "# staged From-Hook: yes"
    );
    checkout.write("a.txt", "four\n");
    git_stage(checkout.path(), None).unwrap();
    git_commit_amend(checkout.path(), "amended".into()).unwrap();
    assert_eq!(logged(), all);
    assert_eq!(checkout.git(&["rev-list", "--count", "HEAD"]), "3");
}

#[test]
fn a_hook_can_refuse_a_commit() {
    let checkout = Checkout::with_filter();
    let head = checkout.git(&["rev-parse", "HEAD"]);
    checkout.write("b.txt", "staged\n");
    git_stage(checkout.path(), None).unwrap();
    checkout.write("a.txt", "two\n");
    let index = fs::read(checkout.full(".git/index")).unwrap();
    checkout.hook(
        "pre-commit",
        "i=0; while [ $i -lt 100 ]; do echo line $i; i=$((i+1)); done; echo no lint; exit 1",
    );
    for result in [
        checkout.commit_selected(&["a.txt"]),
        git_commit(checkout.path(), "staged".into()),
        git_commit_amend(checkout.path(), "amended".into()),
    ] {
        let error = result.unwrap_err();
        assert_eq!(error.kind, GitErrorKind::GitCli);
        assert!(error.context.ends_with("no lint"), "{}", error.context);
        assert!(error.context.lines().count() <= SHOWN_ERROR_LINES + 2);
        assert_eq!(checkout.git(&["rev-parse", "HEAD"]), head);
        checkout.assert_nothing_left_behind();
    }
    // Git writes the times it read, so the entries count and not the bytes.
    assert_eq!(checkout.git(&["diff", "--cached", "--name-only"]), "b.txt");
    assert_eq!(checkout.git(&["diff", "--name-only"]), "a.txt");
    assert!(!index.is_empty());
}

#[test]
fn a_hook_that_changes_files_leaves_a_clean_index() {
    let checkout = Checkout::with_filter();
    checkout.write("other.txt", "other\n");
    checkout.write("staged.txt", "staged\n");
    git_stage(checkout.path(), None).unwrap();
    git_commit(checkout.path(), "second".into()).unwrap();
    checkout.write("staged.txt", "staged for later\n");
    git_stage(checkout.path(), None).unwrap();
    // A formatter that stages what it changed, and a file of its own.
    checkout.hook(
        "pre-commit",
        "echo formatted >> a.txt; echo made > made.txt; echo changed > other.txt\n\
         git add a.txt made.txt other.txt",
    );
    checkout.write("a.txt", "two\n");
    checkout.commit_selected(&["a.txt"]).unwrap();
    assert_eq!(checkout.git(&["show", "HEAD:a.txt"]), "two\nformatted");
    assert_eq!(checkout.git(&["show", "HEAD:made.txt"]), "made");
    assert_eq!(checkout.git(&["show", "HEAD:staged.txt"]), "staged");
    assert_eq!(checkout.git(&["status", "--porcelain"]), "M  staged.txt");
}

#[test]
fn a_program_that_a_hook_leaves_running_does_not_hold_the_commit() {
    let checkout = Checkout::with_filter();
    checkout.hook("post-commit", "sleep 20 &");
    checkout.write("a.txt", "two\n");
    let start = std::time::Instant::now();
    checkout.commit_selected(&["a.txt"]).unwrap();
    assert!(start.elapsed() < std::time::Duration::from_secs(15));
}

#[test]
fn a_commit_is_signed_when_the_repository_asks_for_it() {
    let checkout = Checkout::with_filter();
    let program = checkout.full(".git/sign");
    // What Git reads from a signing program: the state, then the signature.
    fs::write(
        &program,
        "#!/bin/sh\ncat > /dev/null\n\
         printf '\\n[GNUPG:] SIG_CREATED ' >&2\n\
         printf -- '-----BEGIN PGP SIGNATURE-----\\nsigned\\n-----END PGP SIGNATURE-----\\n'\n",
    )
    .unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    checkout.git(&["config", "commit.gpgsign", "true"]);
    checkout.git(&["config", "gpg.program", program.to_str().unwrap()]);
    let is_signed = || {
        checkout
            .git(&["cat-file", "commit", "HEAD"])
            .contains("\ngpgsig ")
    };
    checkout.write("a.txt", "two\n");
    checkout.commit_selected(&["a.txt"]).unwrap();
    assert!(is_signed());
    checkout.write("a.txt", "three\n");
    git_stage(checkout.path(), None).unwrap();
    git_commit(checkout.path(), "staged".into()).unwrap();
    assert!(is_signed());

    let head = checkout.git(&["rev-parse", "HEAD"]);
    fs::write(&program, "#!/bin/sh\necho no key >&2\nexit 1\n").unwrap();
    checkout.write("a.txt", "four\n");
    let error = checkout.commit_selected(&["a.txt"]).unwrap_err();
    assert!(error.context.contains("no key"), "{}", error.context);
    assert_eq!(checkout.git(&["rev-parse", "HEAD"]), head);
}

#[test]
fn a_commit_on_top_of_another_one_that_came_in_between_is_taken_back() {
    let checkout = Checkout::with_filter();
    checkout.write("a.txt", "two\n");
    // `update-ref` needs no index lock. The hook runs too late for Git's own
    // check, so the filter moves the branch, which runs before Git starts.
    let tree = checkout.git(&["rev-parse", "HEAD^{tree}"]);
    checkout.write("b.txt", "other\n");
    let blob = checkout.git(&["hash-object", "-w", "b.txt"]);
    fs::remove_file(checkout.full("b.txt")).unwrap();
    let entry = format!("100644,{blob},b.txt");
    let index = checkout.full(".git/other-index");
    let with_index = |args: &[&str]| {
        let output = windowless_command("git")
            .args(args)
            .current_dir(checkout.root.path())
            .env("GIT_INDEX_FILE", &index)
            .output()
            .unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    };
    with_index(&["read-tree", &tree]);
    with_index(&["update-index", "--add", "--cacheinfo", &entry]);
    let tree = with_index(&["write-tree"]);
    let other = checkout.git(&["commit-tree", &tree, "-p", "HEAD", "-m", "other"]);

    let (root, moved_to) = (checkout.root.path().to_path_buf(), other.clone());
    super::super::workspace_comparison::read_hook::set(move |path| {
        if path == Path::new(".git") {
            let repo = Repository::open(&root).unwrap();
            let id = Oid::from_str(&moved_to).unwrap();
            repo.reference("refs/heads/main", id, true, "other")
                .unwrap();
        }
    });
    let result = checkout.commit_selected(&["a.txt"]);
    super::super::workspace_comparison::read_hook::clear();
    assert_eq!(result.unwrap_err().kind, GitErrorKind::Conflict);
    assert_eq!(checkout.git(&["rev-parse", "HEAD"]), other);
    checkout.assert_nothing_left_behind();
}
