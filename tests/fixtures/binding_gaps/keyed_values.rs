use std::collections::HashMap;

#[derive(Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub sizes: HashMap<Id, u64>,
    pub counts: HashMap<Id, u32>,
    pub shelves: HashMap<Id, Shelf>,
    pub maybe_sizes: Option<HashMap<Id, u64>>,
    pub maybe_shelves: Option<HashMap<Id, Shelf>>,
    pub plain_shelves: HashMap<String, Shelf>,
    pub shelf_list: Vec<Shelf>,
}

pub fn keep(value: Holder) -> Holder {
    value
}
