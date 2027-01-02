use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Id(pub String);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Paths {
    pub paths: HashMap<Id, PathBuf>,
}

pub fn keep_paths(value: Paths) -> Paths {
    value
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Waits {
    pub waits: HashMap<Id, Duration>,
}

pub fn keep_waits(value: Waits) -> Waits {
    value
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelves {
    pub shelves: HashMap<Id, Shelf>,
}

pub fn keep_shelves(value: Shelves) -> Shelves {
    value
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct MaybePaths {
    pub maybe_paths: Option<HashMap<Id, PathBuf>>,
}

pub fn keep_maybe_paths(value: MaybePaths) -> MaybePaths {
    value
}
