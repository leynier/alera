//! The last comparisons, so that the diff of one file shows the text that was
//! compared. All checkouts share one limit, and the longest unused one goes
//! first.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use git2::Oid;

use super::FileChange;

const KEPT_BYTES: usize = 32 * 1024 * 1024;
const KEPT_COMPARISONS: usize = 128;

#[derive(Clone, PartialEq, Eq)]
pub(super) struct ComparisonKey {
    pub(super) workspace: String,
    pub(super) base_oid: String,
    pub(super) tree_oid: String,
}

#[derive(Default)]
pub(super) struct KeptComparison {
    pub(super) changes: Vec<FileChange>,
    /// Content that is in no object store. A file that is missing here has to
    /// be read from the checkout again.
    pub(super) contents: HashMap<Oid, Arc<[u8]>>,
    /// Attribute files whose indexed version the comparison replaced.
    pub(super) replaced_attributes: Vec<Vec<u8>>,
}

#[derive(Default)]
pub(super) struct KeptComparisons {
    /// The most recently used one is last.
    comparisons: VecDeque<(ComparisonKey, Arc<KeptComparison>)>,
}

static KEPT: Mutex<KeptComparisons> = Mutex::new(KeptComparisons {
    comparisons: VecDeque::new(),
});

pub(super) fn kept_comparisons() -> MutexGuard<'static, KeptComparisons> {
    KEPT.lock().unwrap_or_else(PoisonError::into_inner)
}

impl KeptComparisons {
    pub(super) fn find(&mut self, key: &ComparisonKey) -> Option<Arc<KeptComparison>> {
        let position = self.comparisons.iter().position(|(kept, _)| kept == key)?;
        let found = self.comparisons.remove(position)?;
        let comparison = Arc::clone(&found.1);
        self.comparisons.push_back(found);
        Some(comparison)
    }

    pub(super) fn keep(
        &mut self,
        key: ComparisonKey,
        mut comparison: KeptComparison,
    ) -> Arc<KeptComparison> {
        self.comparisons.retain(|(kept, _)| *kept != key);
        // Comparisons that follow each other share the files that stay the same.
        for (id, content) in &mut comparison.contents {
            let shared = self
                .comparisons
                .iter()
                .rev()
                .find_map(|(_, kept)| kept.contents.get(id));
            if let Some(shared) = shared {
                *content = Arc::clone(shared);
            }
        }
        let comparison = Arc::new(comparison);
        self.comparisons.push_back((key, Arc::clone(&comparison)));
        while self.comparisons.len() > KEPT_COMPARISONS || self.bytes() > KEPT_BYTES {
            self.comparisons.pop_front();
        }
        comparison
    }

    #[cfg(test)]
    pub(super) fn forget(&mut self, key: &ComparisonKey) {
        self.comparisons.retain(|(kept, _)| kept != key);
    }

    pub(super) fn bytes(&self) -> usize {
        let mut contents = HashMap::new();
        let mut bytes = 0;
        for (_, comparison) in &self.comparisons {
            for change in &comparison.changes {
                let paths = [&change.old, &change.new].into_iter().flatten();
                bytes += size_of::<FileChange>() + paths.map(|side| side.path.len()).sum::<usize>();
            }
            for (id, content) in &comparison.contents {
                contents.insert(*id, content.len());
            }
        }
        bytes + contents.values().sum::<usize>()
    }
}
