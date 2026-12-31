use ahash::AHashMap;
use std::borrow::Cow;

#[derive(Clone)]
pub struct Store;

impl Store {
    pub fn open() -> Store {
        Store
    }

    pub fn owned(&self, extra: AHashMap<Cow<'static, str>, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn lent(&self, extra: &AHashMap<Cow<'static, str>, serde_json::Value>) -> u32 {
        extra.len() as u32
    }

    pub fn maybe_owned(&self, extra: Option<AHashMap<Cow<'static, str>, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn maybe_lent(&self, extra: Option<&AHashMap<Cow<'static, str>, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub async fn later(&self, extra: Option<&AHashMap<Cow<'static, str>, serde_json::Value>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn detached(extra: &AHashMap<Cow<'static, str>, serde_json::Value>) -> u32 {
        extra.len() as u32
    }
}

pub fn free_owned(extra: AHashMap<Cow<'static, str>, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_lent(extra: &AHashMap<Cow<'static, str>, serde_json::Value>) -> u32 {
    extra.len() as u32
}

pub fn free_maybe_owned(extra: Option<AHashMap<Cow<'static, str>, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_maybe_lent(extra: Option<&AHashMap<Cow<'static, str>, serde_json::Value>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}
