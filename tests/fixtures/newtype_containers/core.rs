use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub items: HashMap<Id, serde_json::Value>,
    pub sorted: BTreeMap<Id, String>,
    pub names: HashMap<String, Id>,
    pub nested: HashMap<String, Vec<Id>>,
    pub maybe_items: Option<HashMap<Id, String>>,
}

pub fn keep(value: Holder) -> Holder {
    value
}
