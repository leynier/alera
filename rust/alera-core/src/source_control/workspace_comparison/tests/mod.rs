//! A comparison gives the results it always gave, and writes nothing.

use std::{
    fs,
    path::{Path, PathBuf},
};

use git2::DiffFlags;

use super::*;

#[cfg(target_os = "linux")]
mod attributes;
mod commits;
mod formats;
#[cfg(target_os = "linux")]
mod interference;
mod kept;
#[cfg(target_os = "linux")]
mod memory;
#[cfg(target_os = "linux")]
mod random;
#[cfg(target_os = "linux")]
mod random_comparisons;
mod reference;

const PRODUCTION: ComparisonLimits = COMPARISON_LIMITS;
/// Nearly every file is above the limit, and little is held.
const TINY: ComparisonLimits = ComparisonLimits {
    file: 40,
    total: 200,
};
/// Every file is small, and none is held.
const NOTHING_HELD: ComparisonLimits = ComparisonLimits {
    file: 1 << 20,
    total: 0,
};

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

    fn pick<'a, T: ?Sized>(&mut self, values: &[&'a T]) -> &'a T {
        values[self.below(values.len())]
    }
}

struct Checkout {
    root: tempfile::TempDir,
}

impl Checkout {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let repo = Repository::init(root.path()).unwrap();
        let mut config = repo.config().unwrap();
        config.set_str("user.name", "Test").unwrap();
        config.set_str("user.email", "test@example.com").unwrap();
        config.set_str("core.autocrlf", "false").unwrap();
        Self { root }
    }

    fn path(&self) -> String {
        self.root.path().to_string_lossy().into_owned()
    }

    fn repo(&self) -> Repository {
        Repository::open(self.root.path()).unwrap()
    }

    fn full(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.full(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn commit(&self) -> Oid {
        let path = self.path();
        crate::source_control::git_stage(path.clone(), None).unwrap();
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
            "work",
            &tree,
            &parents,
        )
        .unwrap()
    }

    /// Every file of the object store with its size.
    fn object_files(&self) -> BTreeMap<PathBuf, u64> {
        fn read(folder: &Path, files: &mut BTreeMap<PathBuf, u64>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    files.insert(path.clone(), 0);
                    read(&path, files);
                } else {
                    let size = path.metadata().unwrap().len();
                    files.insert(path, size);
                }
            }
        }
        let mut files = BTreeMap::new();
        read(&self.repo().commondir().join("objects"), &mut files);
        files
    }
}

fn compare(
    path: &str,
    base: Option<&str>,
    limits: ComparisonLimits,
) -> Result<ComparedWorkspace, GitError> {
    compare_workspace(path, base.map(str::to_owned), None, limits)
}

fn as_json(comparison: &GitWorkspaceComparison) -> String {
    serde_json::to_string_pretty(comparison).unwrap()
}
