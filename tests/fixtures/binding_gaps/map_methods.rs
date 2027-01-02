use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub fn total(&self, sizes: HashMap<String, u64>) -> u64 {
        sizes.values().sum()
    }

    pub fn count(&self, notes: HashMap<u64, serde_json::Value>) -> u64 {
        notes.keys().sum()
    }

    pub fn weigh(&self, shelves: HashMap<u32, Shelf>) -> usize {
        shelves.len()
    }

    pub fn sorted(&self, sizes: BTreeMap<String, u32>) -> u32 {
        sizes.values().sum()
    }

    pub fn borrow(&self, sizes: &HashMap<String, u64>) -> usize {
        sizes.len()
    }

    pub fn maybe(&self, sizes: Option<HashMap<String, u64>>) -> usize {
        sizes.map_or(0, |sizes| sizes.len())
    }
}
