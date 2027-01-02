use std::collections::{BTreeSet, HashSet};

#[derive(Clone)]
pub struct Library {
    names: HashSet<String>,
    ids: HashSet<u64>,
    sizes: BTreeSet<u32>,
    words: Vec<String>,
    totals: Vec<u32>,
}

impl Library {
    pub fn open() -> Library {
        Library {
            names: HashSet::new(),
            ids: HashSet::new(),
            sizes: BTreeSet::new(),
            words: Vec::new(),
            totals: Vec::new(),
        }
    }
    pub fn names(&self) -> &HashSet<String> {
        &self.names
    }
    pub fn ids(&self) -> &HashSet<u64> {
        &self.ids
    }
    pub fn sizes(&self) -> &BTreeSet<u32> {
        &self.sizes
    }
    pub fn words(&self) -> &[String] {
        &self.words
    }
    pub fn totals(&self) -> &[u32] {
        &self.totals
    }
    pub fn maybe_names(&self) -> Option<&HashSet<String>> {
        Some(&self.names)
    }
    pub fn maybe_ids(&self) -> Option<&HashSet<u64>> {
        Some(&self.ids)
    }
}
