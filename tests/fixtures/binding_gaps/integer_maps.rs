use std::collections::HashMap;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub counts: HashMap<String, u32>,
    pub tiny: HashMap<String, u8>,
    pub short: HashMap<String, i16>,
    pub wide: HashMap<String, u64>,
    pub ratios: HashMap<String, f32>,
    pub nested: HashMap<String, Vec<u32>>,
    pub maybe_counts: Option<HashMap<String, u32>>,
}

pub fn keep(value: Holder) -> Holder {
    value
}

impl Holder {
    pub fn size(&self) -> usize {
        self.counts.len()
    }
}
