use std::collections::HashMap;

#[derive(Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

pub fn total(sizes: HashMap<Id, u64>) -> u64 {
    sizes.values().sum()
}

pub fn weigh(shelves: HashMap<Id, Shelf>) -> usize {
    shelves.len()
}

pub fn count(notes: HashMap<Id, serde_json::Value>) -> usize {
    notes.len()
}

pub fn maybe(sizes: Option<HashMap<Id, u64>>) -> usize {
    sizes.map_or(0, |sizes| sizes.len())
}

pub fn borrowed(sizes: &HashMap<Id, u64>) -> usize {
    sizes.len()
}
