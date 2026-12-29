//! Random repositories with a fixed seed, and commits of files chosen in them.

use std::os::unix::{ffi::OsStrExt, fs::PermissionsExt};

use super::*;

const NAMES: &[&[u8]] = &[
    b"a.txt",
    b"b.txt",
    b"c.bin",
    b"d.md",
    b"src/a.txt",
    b"src/deep/b.txt",
    b"src/deep/c.id",
    b"src",
    b"src/deep",
    b"ws/a.txt",
    b"ws/b.txt",
    b"ws/deep/c.txt",
    b"ws/x\xff.txt",
    b"ws/x\xfe.txt",
    b"ws/x\xef\xbf\xbd.txt",
    b"with space.txt",
    b"new\nline.txt",
    b"tab\t\"quote\".txt",
    b"back\\slash.txt",
    b"\xc3\xa9.txt",
    b"-dash",
    b"lib-x/a.txt",
    b"lib/a.txt",
    b"lib.txt",
];

const ATTRIBUTES: &[&str] = &[
    "* text=auto",
    "*.txt text",
    "*.txt -text",
    "*.txt eol=crlf",
    "*.md eol=lf",
    "*.txt text=auto eol=crlf",
    "*.md crlf",
    "*.md crlf=input",
    "*.id ident",
    "*.bin binary",
    "*.txt -diff",
    "*.bin diff",
    "src/* diff=rust",
];

pub(super) struct Case {
    pub(super) checkout: Checkout,
    _worktrees: tempfile::TempDir,
    root: PathBuf,
    pub(super) workspace: String,
    pub(super) random: Random,
}

impl Case {
    pub(super) fn new(seed: u64) -> Self {
        let mut random = Random(seed);
        let checkout = Checkout::new();
        let repo = checkout.repo();
        let mut config = repo.config().unwrap();
        let line_ends = random.pick(&["false", "false", "true", "input"]);
        config.set_str("core.autocrlf", line_ends).unwrap();
        if random.chance(20) {
            let safe = random.pick(&["warn", "false", "binary"]);
            config.set_str("core.safecrlf", safe).unwrap();
        }
        let worktrees = tempfile::tempdir().unwrap();
        let mut case = Self {
            root: checkout.root.path().to_path_buf(),
            workspace: checkout.path(),
            checkout,
            _worktrees: worktrees,
            random,
        };
        if case.random.chance(60) {
            let lines = (0..1 + case.random.below(3))
                .map(|_| case.random.pick(ATTRIBUTES))
                .collect::<Vec<_>>();
            fs::write(case.root.join(".gitattributes"), lines.join("\n")).unwrap();
        }
        fs::write(case.root.join(".gitignore"), "ignored*\n").unwrap();
        if case.random.chance(95) {
            case.mutate(14);
            case.commit("one");
            let repo = case.repo();
            let head = repo.head().unwrap().peel_to_commit().unwrap();
            repo.branch("base", &head, true).unwrap();
            if case.random.chance(50) {
                case.mutate(5);
                case.commit("two");
            }
            if case.random.chance(20) {
                let place = case._worktrees.path().join("linked");
                case.checkout
                    .repo()
                    .worktree("linked", &place, None)
                    .unwrap();
                case.root = place;
            }
        }
        if case.random.chance(60) {
            case.mutate(4);
            case.stage();
        }
        case.mutate(8);
        fs::write(case.root.join("ignored.txt"), "ignored\n").unwrap();
        let folder = case.root.join("ws");
        if case.random.chance(30) && folder.is_dir() {
            case.workspace = folder.to_string_lossy().into_owned();
        } else {
            case.workspace = case.root.to_string_lossy().into_owned();
        }
        case
    }

    /// Edits, adds or deletes attribute files, some of them staged.
    pub(super) fn change_attributes(&mut self) {
        for folder in ["", "src", "ws"] {
            let folder = self.root.join(folder);
            if self.random.chance(40) || !folder.is_dir() {
                continue;
            }
            let file = folder.join(".gitattributes");
            if self.random.chance(40) {
                let _ = fs::remove_file(file);
            } else {
                fs::write(file, self.random.pick(ATTRIBUTES)).unwrap();
            }
            if self.random.chance(20) {
                self.stage();
            }
        }
    }

    pub(super) fn repo(&self) -> Repository {
        Repository::open(&self.root).unwrap()
    }

    fn stage(&self) {
        // `safecrlf` can refuse a file. What was taken by then stays staged.
        let repo = self.repo();
        let mut index = repo.index().unwrap();
        let _ = index.add_all(["*"], git2::IndexAddOption::DEFAULT, None);
        index.write().unwrap();
    }

    fn commit(&self, message: &str) {
        self.stage();
        let repo = self.repo();
        let tree = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        let signature = repo.signature().unwrap();
        let parent = repo.head().ok().map(|head| head.peel_to_commit().unwrap());
        let parents = parent.iter().collect::<Vec<_>>();
        repo.commit(
            Some("HEAD"),
            &signature,
            &signature,
            message,
            &tree,
            &parents,
        )
        .unwrap();
    }

    fn mutate(&mut self, steps: usize) {
        for _ in 0..1 + self.random.below(steps) {
            self.step();
        }
    }

    fn some_path(&mut self) -> PathBuf {
        self.root.join(Path::new(std::ffi::OsStr::from_bytes(
            self.random.pick(NAMES),
        )))
    }

    /// The regular files that can be changed, in a fixed order.
    fn files(&self) -> Vec<PathBuf> {
        let mut names = NAMES.to_vec();
        names.sort_unstable();
        let paths = names.into_iter().map(|name| {
            let name = Path::new(std::ffi::OsStr::from_bytes(name));
            self.root.join(name)
        });
        paths
            .filter(|path| path.symlink_metadata().is_ok_and(|found| found.is_file()))
            .collect()
    }

    fn step(&mut self) {
        let action = self.random.below(12);
        let mut path = self.some_path();
        let files = self.files();
        if (4..=8).contains(&action) && !files.is_empty() {
            path = files[self.random.below(files.len())].clone();
        }
        let is_file = path.symlink_metadata().is_ok_and(|found| found.is_file());
        match action {
            0..=3 => {
                let content = self.content();
                self.place(&path, |path| fs::write(path, content).unwrap());
            }
            4 | 5 if is_file => {
                let content = self.edited(&fs::read(&path).unwrap());
                fs::write(&path, content).unwrap();
            }
            6 if is_file => fs::remove_file(&path).unwrap(),
            7 | 8 if is_file => {
                let target = self.some_path();
                let mut content = fs::read(&path).unwrap();
                if self.random.chance(60) {
                    content = self.edited(&content);
                }
                fs::remove_file(&path).unwrap();
                self.place(&target, |target| fs::write(target, content).unwrap());
            }
            9 => {
                let target = self.random.pick(&["a.txt", "nowhere", "../b.txt"]);
                self.place(&path, |path| {
                    std::os::unix::fs::symlink(target, path).unwrap()
                });
            }
            10 if is_file => {
                let mode = if self.random.chance(50) { 0o755 } else { 0o644 };
                fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            }
            11 if self.random.chance(40) => {
                let nested = self.root.join("nested");
                let repo = Repository::init(&nested).unwrap();
                if self.random.chance(90) {
                    let tree = repo.treebuilder(None).unwrap().write().unwrap();
                    let time = git2::Time::new(self.random.below(1000) as i64, 0);
                    let signature = git2::Signature::new("t", "t@example.com", &time).unwrap();
                    let tree = repo.find_tree(tree).unwrap();
                    let id = repo
                        .commit(None, &signature, &signature, "nested", &tree, &[])
                        .unwrap();
                    repo.reference("refs/heads/n", id, true, "test").unwrap();
                    repo.set_head("refs/heads/n").unwrap();
                }
            }
            _ => {}
        }
    }

    /// Removes what is in the way of [path] and calls [put].
    fn place(&self, path: &Path, put: impl FnOnce(&Path)) {
        let parent = path.parent().unwrap();
        for folder in parent.ancestors().take_while(|folder| *folder != self.root) {
            if folder.symlink_metadata().is_ok_and(|found| !found.is_dir()) {
                fs::remove_file(folder).unwrap();
            }
        }
        fs::create_dir_all(parent).unwrap();
        match path.symlink_metadata() {
            Ok(found) if found.is_dir() => fs::remove_dir_all(path).unwrap(),
            Ok(_) => fs::remove_file(path).unwrap(),
            Err(_) => {}
        }
        put(path);
    }

    fn line(&mut self, end: &str) -> String {
        let number = self.random.below(5000);
        format!("{}line {number}{end}", " ".repeat(self.random.below(3)))
    }

    fn content(&mut self) -> Vec<u8> {
        let end = self.random.pick(&["\n", "\n", "\r\n"]);
        let count = [0, 1, 3, 8, 40, 300][self.random.below(6)];
        let mut content = String::new();
        for _ in 0..count {
            content.push_str(&self.line(end));
        }
        let mut content = content.into_bytes();
        match self.random.below(14) {
            0 => content.extend_from_slice(b"no newline"),
            1 => content.extend_from_slice(b"\x1a"),
            2 => content.extend_from_slice(b"\0binary\r\n"),
            3 => content.extend_from_slice(b"mixed\r\nends\nand\rmore\r"),
            4 => content.extend_from_slice(b"\x01\x02\x03\r\n"),
            5 => content.splice(0..0, *b"\xff\xfeA\0").for_each(drop),
            6 => content.splice(0..0, *b"$Id: 1234 $\n").for_each(drop),
            _ => {}
        }
        content
    }

    fn edited(&mut self, content: &[u8]) -> Vec<u8> {
        let changed = [0, 5, 30, 50, 60, 100][self.random.below(6)];
        let mut edited = Vec::new();
        for line in content.split_inclusive(|byte| *byte == b'\n') {
            if self.random.chance(changed) {
                let end = if line.ends_with(b"\r\n") {
                    "\r\n"
                } else {
                    "\n"
                };
                edited.extend_from_slice(self.line(end).as_bytes());
            } else {
                edited.extend_from_slice(line);
            }
        }
        edited
    }
}

#[test]
fn random_selected_commits_store_all_and_only_what_they_need() {
    let mut commits = 0;
    for seed in 5000..5060 {
        let mut case = Case::new(seed);
        let path = case.workspace.clone();
        let Ok(compared) = ComparedWorkspace::with_head(&path) else {
            continue;
        };
        let repo = case.repo();
        let on_branch = repo.head().is_ok_and(|head| head.is_branch());
        let entries = &compared.comparison.entries;
        if entries.is_empty() || !on_branch {
            continue;
        }
        let (chosen, left): (Vec<_>, Vec<_>) = entries.iter().partition(|_| case.random.chance(50));
        if chosen.is_empty() {
            continue;
        }
        let before = commits::object_ids(&case.checkout);
        let files = chosen.iter().map(|entry| entry.path.clone()).collect();
        let committed = crate::source_control::git_commit_selected(
            path.clone(),
            compared.comparison.clone(),
            files,
            "chosen".into(),
        );
        // Names that a request cannot tell apart are refused.
        let Ok(commit) = committed else { continue };
        commits += 1;
        let commit = Oid::from_str(&commit).unwrap();
        let reachable = commits::commit_objects(&path, commit);
        for id in commits::object_ids(&case.checkout) {
            assert!(
                before.contains(&id) || reachable.contains(&id),
                "case {seed}: {id}"
            );
        }

        let paths = GitPathContext::new(&repo, &path).unwrap();
        let committed = repo.find_commit(commit).unwrap();
        let parent = committed.parent(0).unwrap().tree().unwrap();
        let tree = committed.tree().unwrap();
        for entry in &chosen {
            let file = paths.to_repo_path(&entry.path);
            let expected = compared.index.get_path(Path::new(&file), 0);
            let found = tree.get_path(Path::new(&file)).ok();
            assert_eq!(
                found
                    .filter(|found| found.kind() != Some(ObjectType::Tree))
                    .map(|found| found.id()),
                expected.map(|expected| expected.id),
                "case {seed}: {file}"
            );
        }
        for entry in &left {
            let file = paths.to_repo_path(&entry.path);
            let id = |tree: &git2::Tree<'_>| tree.get_path(Path::new(&file)).ok().map(|e| e.id());
            let replaced = chosen.iter().any(|chosen| {
                let chosen = [Some(&chosen.path), chosen.old_path.as_ref()];
                chosen.into_iter().flatten().any(|chosen| {
                    let chosen = paths.to_repo_path(chosen);
                    file.starts_with(&format!("{chosen}/")) || chosen.starts_with(&file)
                })
            });
            assert!(replaced || id(&tree) == id(&parent), "case {seed}: {file}");
        }
    }
    assert!(commits > 10, "only {commits} commits");
}
