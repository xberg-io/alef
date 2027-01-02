use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Size(pub u64);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub counts: Arc<HashMap<String, u32>>,
    pub wide: Arc<HashMap<String, u64>>,
    pub maybe_counts: Option<Arc<HashMap<String, u32>>>,
    pub keyed: Arc<HashMap<Id, u64>>,
    pub sizes: HashMap<String, Size>,
    pub maybe_sizes: Option<HashMap<String, Size>>,
}

pub fn keep(value: Holder) -> Holder {
    value
}

impl Holder {
    pub fn size(&self) -> usize {
        self.counts.len()
    }
}
