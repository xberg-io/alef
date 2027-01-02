use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Leaf {
    pub label: String,
}

#[derive(Debug)]
pub struct MapError;

impl std::fmt::Display for MapError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("map")
    }
}

impl std::error::Error for MapError {}

pub fn trees() -> BTreeMap<u32, String> {
    BTreeMap::new()
}

pub fn maybe_trees() -> Option<BTreeMap<String, u32>> {
    None
}

pub fn try_trees() -> Result<BTreeMap<String, String>, MapError> {
    Ok(BTreeMap::new())
}

pub fn leaves() -> BTreeMap<String, Leaf> {
    BTreeMap::new()
}

pub fn hashed() -> HashMap<String, String> {
    HashMap::new()
}

pub fn meta() -> HashMap<String, serde_json::Value> {
    HashMap::new()
}

pub fn maybe_meta() -> Option<BTreeMap<String, serde_json::Value>> {
    None
}

pub fn try_meta() -> Result<BTreeMap<String, serde_json::Value>, MapError> {
    Ok(BTreeMap::new())
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub fn index(&self) -> BTreeMap<String, u32> {
        BTreeMap::new()
    }

    pub fn meta(&self) -> HashMap<String, serde_json::Value> {
        HashMap::new()
    }
}

pub struct Vault {
    kept: BTreeMap<String, u32>,
    meta: BTreeMap<String, serde_json::Value>,
}

impl Vault {
    pub fn open() -> Vault {
        Vault {
            kept: BTreeMap::new(),
            meta: BTreeMap::new(),
        }
    }

    pub fn copied(&self) -> BTreeMap<String, u32> {
        self.kept.clone()
    }

    pub fn borrowed(&self) -> &BTreeMap<String, u32> {
        &self.kept
    }

    pub fn meta(&self) -> BTreeMap<String, serde_json::Value> {
        BTreeMap::new()
    }

    pub fn borrowed_meta(&self) -> &BTreeMap<String, serde_json::Value> {
        &self.meta
    }

    pub async fn meta_later(&self) -> HashMap<String, serde_json::Value> {
        HashMap::new()
    }

    pub async fn later(&self) -> BTreeMap<String, u32> {
        self.kept.clone()
    }
}
