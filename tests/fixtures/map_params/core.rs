use ahash::AHashMap;
use std::collections::{BTreeMap, HashMap};

/// Item.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Item {
    /// Size.
    pub size: u32,
}

/// Mode.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// Fast.
    #[default]
    Fast,
    /// Slow.
    Slow,
}

/// Store.
#[derive(Debug, Clone, Default)]
pub struct Store;

impl Store {
    /// Open.
    pub fn open() -> Store {
        Store
    }

    /// tree_mut.
    pub fn tree_mut(&self, extra: &mut BTreeMap<String, String>) -> u32 {
        extra.len() as u32
    }

    /// tree_maybe_mut.
    pub fn tree_maybe_mut(&self, extra: Option<&mut BTreeMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// ahash_mut.
    pub fn ahash_mut(&self, extra: &mut AHashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    /// ahash_maybe_mut.
    pub fn ahash_maybe_mut(&self, extra: Option<&mut AHashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// ahash_lent.
    pub fn ahash_lent(&self, extra: &AHashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    /// ahash_maybe_lent.
    pub fn ahash_maybe_lent(&self, extra: Option<&AHashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// hash_mut.
    pub fn hash_mut(&self, extra: &mut HashMap<String, String>) -> u32 {
        extra.len() as u32
    }

    /// hash_maybe_mut.
    pub fn hash_maybe_mut(&self, extra: Option<&mut HashMap<String, String>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// tree_struct_owned.
    pub fn tree_struct_owned(&self, extra: BTreeMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    /// tree_struct_lent.
    pub fn tree_struct_lent(&self, extra: &BTreeMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    /// tree_struct_maybe_lent.
    pub fn tree_struct_maybe_lent(&self, extra: Option<&BTreeMap<String, Item>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// tree_enum_owned.
    pub fn tree_enum_owned(&self, extra: BTreeMap<String, Mode>) -> u32 {
        extra.len() as u32
    }

    /// tree_enum_lent.
    pub fn tree_enum_lent(&self, extra: &BTreeMap<String, Mode>) -> u32 {
        extra.len() as u32
    }

    /// tree_enum_maybe_lent.
    pub fn tree_enum_maybe_lent(&self, extra: Option<&BTreeMap<String, Mode>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// hash_struct_owned.
    pub fn hash_struct_owned(&self, extra: HashMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    /// hash_struct_lent.
    pub fn hash_struct_lent(&self, extra: &HashMap<String, Item>) -> u32 {
        extra.len() as u32
    }

    /// hash_struct_maybe_lent.
    pub fn hash_struct_maybe_lent(&self, extra: Option<&HashMap<String, Item>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    /// hash_enum_owned.
    pub fn hash_enum_owned(&self, extra: HashMap<String, Mode>) -> u32 {
        extra.len() as u32
    }

    /// hash_enum_lent.
    pub fn hash_enum_lent(&self, extra: &HashMap<String, Mode>) -> u32 {
        extra.len() as u32
    }

    /// hash_enum_maybe_lent.
    pub fn hash_enum_maybe_lent(&self, extra: Option<&HashMap<String, Mode>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }
}

/// tree_mut.
pub fn free_tree_mut(extra: &mut BTreeMap<String, String>) -> u32 {
    extra.len() as u32
}

/// tree_maybe_mut.
pub fn free_tree_maybe_mut(extra: Option<&mut BTreeMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// ahash_mut.
pub fn free_ahash_mut(extra: &mut AHashMap<String, String>) -> u32 {
    extra.len() as u32
}

/// ahash_maybe_mut.
pub fn free_ahash_maybe_mut(extra: Option<&mut AHashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// hash_mut.
pub fn free_hash_mut(extra: &mut HashMap<String, String>) -> u32 {
    extra.len() as u32
}

/// hash_maybe_mut.
pub fn free_hash_maybe_mut(extra: Option<&mut HashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// tree_struct_owned.
pub fn free_tree_struct_owned(extra: BTreeMap<String, Item>) -> u32 {
    extra.len() as u32
}

/// tree_struct_lent.
pub fn free_tree_struct_lent(extra: &BTreeMap<String, Item>) -> u32 {
    extra.len() as u32
}

/// tree_struct_maybe_lent.
pub fn free_tree_struct_maybe_lent(extra: Option<&BTreeMap<String, Item>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// tree_enum_owned.
pub fn free_tree_enum_owned(extra: BTreeMap<String, Mode>) -> u32 {
    extra.len() as u32
}

/// tree_enum_lent.
pub fn free_tree_enum_lent(extra: &BTreeMap<String, Mode>) -> u32 {
    extra.len() as u32
}

/// tree_enum_maybe_lent.
pub fn free_tree_enum_maybe_lent(extra: Option<&BTreeMap<String, Mode>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// hash_struct_owned.
pub fn free_hash_struct_owned(extra: HashMap<String, Item>) -> u32 {
    extra.len() as u32
}

/// hash_struct_lent.
pub fn free_hash_struct_lent(extra: &HashMap<String, Item>) -> u32 {
    extra.len() as u32
}

/// hash_struct_maybe_lent.
pub fn free_hash_struct_maybe_lent(extra: Option<&HashMap<String, Item>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// hash_enum_owned.
pub fn free_hash_enum_owned(extra: HashMap<String, Mode>) -> u32 {
    extra.len() as u32
}

/// hash_enum_lent.
pub fn free_hash_enum_lent(extra: &HashMap<String, Mode>) -> u32 {
    extra.len() as u32
}

/// hash_enum_maybe_lent.
pub fn free_hash_enum_maybe_lent(extra: Option<&HashMap<String, Mode>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

/// free_ahash_lent.
pub fn free_ahash_lent(extra: &AHashMap<String, String>) -> u32 {
    extra.len() as u32
}

/// free_ahash_maybe_lent.
pub fn free_ahash_maybe_lent(extra: Option<&AHashMap<String, String>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}
