use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub names: Arc<HashMap<Id, String>>,
    pub maybe_names: Option<Arc<HashMap<Id, String>>>,
}

pub fn keep(value: Holder) -> Holder {
    value
}
