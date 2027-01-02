use std::collections::HashMap;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub fn count(&self, notes: HashMap<u64, serde_json::Value>) -> u64 {
        notes.keys().sum()
    }

    pub fn total(&self, sizes: HashMap<String, u64>) -> u64 {
        sizes.values().sum()
    }

    pub fn weigh(&self, shelves: HashMap<u32, Shelf>) -> usize {
        shelves.len()
    }
}
