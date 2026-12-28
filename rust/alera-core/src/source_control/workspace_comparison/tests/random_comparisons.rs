//! Random repositories compare as they did when every file was stored, and get
//! no objects. Above the limits there is one difference, which is counted: a new
//! file that is not held is no rename, unless the repository has its content.

use std::collections::{BTreeMap, BTreeSet};

use super::super::memory_objects::has_object;
use super::random::Case;
use super::reference::{reference_comparison, reference_patch};
use super::*;

/// `COMPARISON_CASES` runs more repositories than the default.
const CASES: u64 = 120;

type PatchText = (Vec<u8>, bool);

struct Outcome {
    comparison: GitWorkspaceComparison,
    patches: Vec<PatchText>,
    /// Files whose content is neither held nor in the repository.
    dropped: BTreeSet<String>,
}

fn outcome(
    path: &str,
    base: Option<&str>,
    limits: ComparisonLimits,
) -> Result<Outcome, GitErrorKind> {
    let compared = compare(path, base, limits).map_err(|error| error.kind)?;
    let contents = &compared.kept.contents;
    let held = contents.values().map(|content| content.len());
    assert!(held.sum::<usize>() as u64 <= limits.total);
    let repo = open_repo(path).unwrap();
    let paths = GitPathContext::new(&repo, path).unwrap();
    let mut patches = Vec::new();
    let mut dropped = BTreeSet::new();
    for entry in &compared.comparison.entries {
        let shown = paths.to_repo_path(&entry.path);
        let changes = &compared.kept.changes;
        // A name with a backslash is shown as another one, and has no patch.
        let Some(change) = changes.iter().find(|change| change.shown_path() == shown) else {
            patches.push((Vec::new(), false));
            continue;
        };
        patches.push(patch_text(path, &compared.kept, change).unwrap());
    }
    for change in &compared.kept.changes {
        let Some(new) = &change.new else { continue };
        let is_known = contents.contains_key(&new.id) || new.mode == checkout::COMMIT_MODE;
        if !is_known && !has_object(&repo, new.id).unwrap() {
            dropped.extend(paths.to_workspace_path(&change.shown_path()));
        }
    }
    Ok(Outcome {
        comparison: compared.comparison,
        patches,
        dropped,
    })
}

struct Expected {
    comparison: GitWorkspaceComparison,
    /// The same without a search for renames.
    plain: GitWorkspaceComparison,
}

#[derive(Default, Debug)]
struct Differences {
    /// Renames that are shown as a deleted and a new file.
    split: usize,
    /// Other files that became the rename, or changed partner, instead.
    retaken: usize,
    /// Comparisons where only the two rows of one path, deleted and new again,
    /// changed places.
    reordered: usize,
}

fn text(entry: &GitChangeEntry) -> String {
    serde_json::to_string(entry).unwrap()
}

impl Expected {
    /// [entry] as text, or only its path and status when two files are shown
    /// alike, since a rename does not say which of them it was.
    fn label(&self, entry: &GitChangeEntry) -> String {
        let entries = self.plain.entries.iter();
        let alike =
            entries.filter(|plain| plain.path == entry.path && plain.status == entry.status);
        if alike.count() > 1 {
            return format!("{} {:?}", entry.path, entry.status);
        }
        text(entry)
    }

    /// The deleted and the new file that [entry] was made of.
    fn split(&self, entry: &GitChangeEntry) -> [String; 2] {
        let find = |path: &str, status| {
            let mut entries = self.plain.entries.iter();
            self.label(
                entries
                    .find(|plain| plain.path == path && plain.status == status)
                    .unwrap(),
            )
        };
        [
            find(entry.old_path.as_ref().unwrap(), GitChangeStatus::Deleted),
            find(&entry.path, GitChangeStatus::Added),
        ]
    }

    /// Everything but renames has to be equal. A rename may only be missing when
    /// its new file was dropped, and then both of its files have to be there.
    fn check(&self, found: &Outcome, case: &str, differences: &mut Differences) {
        if as_json(&found.comparison) == as_json(&self.comparison) {
            return;
        }
        let (found, dropped) = (&found.comparison, &found.dropped);
        let is_rename = |entry: &&GitChangeEntry| entry.status == GitChangeStatus::Renamed;
        let texts = |comparison: &GitWorkspaceComparison| {
            comparison.entries.iter().map(text).collect::<BTreeSet<_>>()
        };
        let (all_expected, all_found) = (texts(&self.comparison), texts(found));
        let split = self.comparison.entries.iter().filter(is_rename);
        let split = split.filter(|entry| dropped.contains(&entry.path)).count();
        assert!(!dropped.is_empty(), "{case}: {}", as_json(found));
        if split == 0 {
            differences.reordered += 1;
            let equal = (all_expected.clone(), self.comparison.entries.len());
            assert_eq!((all_found.clone(), found.entries.len()), equal, "{case}");
        }
        differences.split += split;

        let normal = |comparison: &GitWorkspaceComparison, other: &BTreeSet<String>| {
            let mut entries = Vec::new();
            for entry in &comparison.entries {
                if is_rename(&entry) && !other.contains(&text(entry)) {
                    entries.extend(self.split(entry));
                } else {
                    entries.push(self.label(entry));
                }
            }
            entries.sort();
            entries
        };
        assert_eq!(
            normal(found, &all_expected),
            normal(&self.comparison, &all_found),
            "{case}"
        );
        let renames = found.entries.iter().filter(is_rename);
        for entry in renames.filter(|entry| !all_expected.contains(&text(entry))) {
            assert!(!dropped.contains(&entry.path), "{case}: {}", entry.path);
            differences.retaken += 1;
        }
        let lines = |count: fn(&GitChangeEntry) -> Option<u32>| {
            found.entries.iter().filter_map(count).sum::<u32>()
        };
        assert_eq!(found.added, lines(|entry| entry.added), "{case}");
        assert_eq!(found.removed, lines(|entry| entry.removed), "{case}");
        let ids = |comparison: &GitWorkspaceComparison| {
            [
                &comparison.tree_oid,
                &comparison.index_oid,
                &comparison.base_oid,
            ]
            .map(String::clone)
        };
        assert_eq!(ids(found), ids(&self.comparison), "{case}");
    }

    fn check_patches(&self, path: &str, found: &Outcome, case: &str) {
        let expected = self
            .comparison
            .entries
            .iter()
            .map(text)
            .collect::<BTreeSet<_>>();
        for (entry, patch) in found.comparison.entries.iter().zip(&found.patches) {
            let same_path = |other: &&GitChangeEntry| other.path == entry.path;
            // A path that is deleted and new again shows the patch of whichever
            // comes first, and that depends on the renames beside it.
            let entries = &found.comparison.entries;
            let is_twice = entries.iter().filter(same_path).count() > 1;
            if is_twice && !found.dropped.is_empty() {
                continue;
            }
            let is_known = expected.contains(&text(entry));
            let is_split = self.plain.entries.iter().filter(same_path).count() == 1;
            if !is_known && !is_split {
                continue;
            }
            let renames = is_known;
            let wanted = if entry.is_binary && found.dropped.contains(&entry.path) {
                (Vec::new(), false)
            } else if entry.status == GitChangeStatus::Renamed && !is_known {
                continue;
            } else {
                reference_patch(path, &self.comparison, &entry.path, renames)
            };
            assert!(*patch == wanted, "{case}: patch of {}", entry.path);
        }
    }
}

fn setting(name: &str, default: u64) -> u64 {
    let value = std::env::var(name).ok();
    value
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

#[test]
fn random_repositories_compare_as_before_and_get_no_objects() {
    let cases = setting("COMPARISON_CASES", CASES);
    let first = setting("COMPARISON_FIRST_CASE", 0);
    let mut seen = BTreeMap::<String, usize>::new();
    let mut refused = 0;
    let mut differences = Differences::default();
    for seed in first..first + cases {
        let mut case = Case::new(seed);
        let path = case.workspace.clone();
        let has_base = case.repo().find_reference("refs/heads/base").is_ok();
        let base = (has_base && case.random.chance(50)).then_some("base");
        let before = case.checkout.object_files();
        let results = [PRODUCTION, TINY, NOTHING_HELD].map(|limits| outcome(&path, base, limits));
        assert_eq!(case.checkout.object_files(), before, "case {seed}");

        let reference = |renames| {
            reference_comparison(&path, base.map(str::to_owned), renames, &mut |_| {})
                .map_err(|error| error.kind)
        };
        let expected = reference(true).map(|comparison| Expected {
            comparison,
            plain: reference(false).unwrap(),
        });
        refused += usize::from(expected.is_err());
        for entry in expected
            .iter()
            .flat_map(|expected| &expected.comparison.entries)
        {
            *seen.entry(format!("{:?}", entry.status)).or_default() += 1;
            *seen.entry("Binary".into()).or_default() += usize::from(entry.is_binary);
        }
        for (result, limits) in results.iter().zip(["production", "tiny", "nothing held"]) {
            let case = format!("case {seed}, {limits}");
            match (result, &expected) {
                (Ok(result), Ok(expected)) => {
                    if limits == "production" {
                        assert!(result.dropped.is_empty(), "{case}");
                    }
                    expected.check(result, &case, &mut differences);
                    expected.check_patches(&path, result, &case);
                }
                (Err(result), Err(expected)) => assert_eq!(result, expected, "{case}"),
                (result, expected) => panic!(
                    "{case}: {:?} instead of {:?}",
                    result.as_ref().map(|found| as_json(&found.comparison)),
                    expected
                        .as_ref()
                        .map(|expected| as_json(&expected.comparison)),
                ),
            }
        }
    }
    println!("{cases} repositories, {refused} refused, {seen:?}, above the limits {differences:?}");
    assert!(refused as u64 <= cases / 6);
    assert_eq!(seen.len(), 5);
    assert!(seen.values().all(|count| *count as u64 > cases / 12));
    assert!(differences.split as u64 > cases / 50);
}

/// Files that were not held are stored later, and have to become the same
/// objects although their attributes changed.
#[test]
fn changed_attributes_leave_every_file_what_it_was() {
    let mut stored = 0;
    for seed in 7000..7000 + setting("COMPARISON_CASES", CASES) {
        for limits in [TINY, NOTHING_HELD] {
            let mut case = Case::new(seed);
            case.change_attributes();
            let path = case.workspace.clone();
            let Ok(compared) = compare(&path, None, limits) else {
                continue;
            };
            let found = outcome(&path, None, limits).unwrap();
            let repo = case.repo();
            let mut files = compared.files(&repo);
            for change in &compared.kept.changes {
                let Some(new) = &change.new else { continue };
                let entry = files
                    .store(git_path(&new.path).unwrap())
                    .unwrap_or_else(|error| {
                        panic!("case {seed}: {} {error:?}", change.shown_path())
                    });
                assert_eq!(entry.unwrap().id, new.id, "case {seed}");
                stored += 1;
            }
            let reference = |renames| reference_comparison(&path, None, renames, &mut |_| {});
            let expected = Expected {
                comparison: reference(true).unwrap(),
                plain: reference(false).unwrap(),
            };
            expected.check(&found, &format!("case {seed}"), &mut Differences::default());
        }
    }
    assert!(stored > 200, "only {stored} files");
}
