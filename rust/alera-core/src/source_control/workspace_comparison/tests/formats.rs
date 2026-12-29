//! Git's tree format, against the trees libgit2 writes.

use super::super::tree_ids::tree_of;
use super::*;

const PARTS: &[&str] = &[
    "a", "a.b", "a-b", "a0", "ab", "b", "B", "lib", "lib.rs", "lib-x", "z z", "\u{e9}", "\"q\"",
];

#[test]
fn tree_ids_are_those_of_libgit2() {
    let checkout = Checkout::new();
    let objects = ComparisonObjects::open(&checkout.path()).unwrap();
    let blob = objects.add(ObjectType::Blob, b"content").unwrap();
    let other = objects.add(ObjectType::Blob, b"other").unwrap();
    for seed in 0..500 {
        let mut random = Random(seed);
        let mut index = Index::new().unwrap();
        for _ in 0..random.below(60) {
            let depth = 1 + random.below(4);
            let parts = (0..depth).map(|_| random.pick(PARTS)).collect::<Vec<_>>();
            let mode = [0o100644, 0o100755, 0o120000, 0o160000][random.below(4)];
            let id = if random.chance(50) { blob } else { other };
            let entry = index_entry(parts.join("/").as_bytes(), mode, id);
            // libgit2 can keep a file beside a folder of its name, which a
            // checkout cannot have.
            let folder = [entry.path.as_slice(), b"/"].concat();
            if index.iter().all(|other| !other.path.starts_with(&folder)) {
                index.add(&entry).unwrap();
            }
        }
        let expected = index.write_tree_to(objects.repo()).unwrap();
        let files = index.iter().map(|entry| (entry.path, entry.mode, entry.id));
        let tree = tree_of(files, |tree| {
            Ok(Oid::hash_object(ObjectType::Tree, tree).unwrap())
        });
        assert_eq!(tree.unwrap(), expected, "{seed}");
    }
}
