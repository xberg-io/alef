use ahash::AHashMap;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Item {
    pub size: u32,
}

#[derive(Clone)]
pub struct Store;

impl Store {
    pub fn open() -> Store {
        Store
    }

    pub fn tree_owned(&self, extra: BTreeMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn tree_lent(&self, extra: &BTreeMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn tree_maybe_owned(&self, extra: Option<BTreeMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn tree_maybe_lent(&self, extra: Option<&BTreeMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn hash_owned(&self, extra: HashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn hash_lent(&self, extra: &HashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn hash_maybe_owned(&self, extra: Option<HashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn hash_maybe_lent(&self, extra: Option<&HashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_owned(&self, extra: AHashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_lent(&self, extra: &AHashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_maybe_owned(&self, extra: Option<AHashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_maybe_lent(&self, extra: Option<&AHashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn json_owned(&self, extra: HashMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn json_lent(&self, extra: &HashMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn json_maybe_owned(&self, extra: Option<HashMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn json_maybe_lent(&self, extra: Option<&HashMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn tree_json_owned(&self, extra: BTreeMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn tree_json_lent(&self, extra: &BTreeMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn tree_json_maybe_owned(&self, extra: Option<BTreeMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn tree_json_maybe_lent(&self, extra: Option<&BTreeMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_json_owned(&self, extra: AHashMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_json_lent(&self, extra: &AHashMap<String, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_json_maybe_owned(&self, extra: Option<AHashMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_json_maybe_lent(&self, extra: Option<&AHashMap<String, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn items_owned(&self, extra: AHashMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    pub fn items_lent(&self, extra: &AHashMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    pub fn items_maybe_owned(&self, extra: Option<AHashMap<String, Item>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn items_maybe_lent(&self, extra: Option<&AHashMap<String, Item>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn item_lists_owned(&self, extra: AHashMap<String, Vec<Item>>) -> u32 {
        extra.len() as u32
    }

    pub fn item_lists_lent(&self, extra: &AHashMap<String, Vec<Item>>) -> u32 {
        extra.len() as u32
    }

    pub fn item_lists_maybe_owned(&self, extra: Option<AHashMap<String, Vec<Item>>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn item_lists_maybe_lent(&self, extra: Option<&AHashMap<String, Vec<Item>>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn hash_in_place(&self, extra: &mut HashMap<String, String>) -> u32 {
        extra.len() as u32
    }
}

pub fn free_tree_owned(extra: BTreeMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_tree_lent(extra: &BTreeMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_tree_maybe_owned(extra: Option<BTreeMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_tree_maybe_lent(extra: Option<&BTreeMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_hash_owned(extra: HashMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_hash_lent(extra: &HashMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_hash_maybe_owned(extra: Option<HashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_hash_maybe_lent(extra: Option<&HashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_owned(extra: AHashMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_lent(extra: &AHashMap<String, String>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_maybe_owned(extra: Option<AHashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_maybe_lent(extra: Option<&AHashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_json_owned(extra: HashMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_json_lent(extra: &HashMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_json_maybe_owned(extra: Option<HashMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_json_maybe_lent(extra: Option<&HashMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_tree_json_owned(extra: BTreeMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_tree_json_lent(extra: &BTreeMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_tree_json_maybe_owned(extra: Option<BTreeMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_tree_json_maybe_lent(extra: Option<&BTreeMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_json_owned(extra: AHashMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_json_lent(extra: &AHashMap<String, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_json_maybe_owned(extra: Option<AHashMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_json_maybe_lent(extra: Option<&AHashMap<String, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_items_owned(extra: AHashMap<String, Item>) -> u32 {
    extra.len() as u32
}

pub fn free_items_lent(extra: &AHashMap<String, Item>) -> u32 {
    extra.len() as u32
}

pub fn free_items_maybe_owned(extra: Option<AHashMap<String, Item>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_items_maybe_lent(extra: Option<&AHashMap<String, Item>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_item_lists_owned(extra: AHashMap<String, Vec<Item>>) -> u32 {
    extra.len() as u32
}

pub fn free_item_lists_lent(extra: &AHashMap<String, Vec<Item>>) -> u32 {
    extra.len() as u32
}

pub fn free_item_lists_maybe_owned(extra: Option<AHashMap<String, Vec<Item>>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_item_lists_maybe_lent(extra: Option<&AHashMap<String, Vec<Item>>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_hash_in_place(extra: &mut HashMap<String, String>) -> u32 {
    extra.len() as u32
}
