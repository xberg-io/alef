use ahash::AHashMap;
use std::borrow::Cow;
use std::collections::HashMap;

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub enum Level {
    #[default]
    Low,
    High,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tag {
    pub name: String,
}

#[derive(Clone)]
pub struct Store;

impl Store {
    pub fn open() -> Store {
        Store
    }

    pub fn levels_owned(&self, extra: HashMap<String, Level>) -> u32 {
        extra.len() as u32
    }

    pub fn levels_lent(&self, extra: &HashMap<String, Level>) -> u32 {
        extra.len() as u32
    }

    pub fn levels_maybe_owned(&self, extra: Option<HashMap<String, Level>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn levels_maybe_lent(&self, extra: Option<&HashMap<String, Level>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn level_lists_owned(&self, extra: HashMap<String, Vec<Level>>) -> u32 {
        extra.len() as u32
    }

    pub fn level_lists_lent(&self, extra: &HashMap<String, Vec<Level>>) -> u32 {
        extra.len() as u32
    }

    pub fn level_lists_maybe_owned(&self, extra: Option<HashMap<String, Vec<Level>>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn level_lists_maybe_lent(&self, extra: Option<&HashMap<String, Vec<Level>>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_levels_owned(&self, extra: AHashMap<String, Level>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_levels_lent(&self, extra: &AHashMap<String, Level>) -> u32 {
        extra.len() as u32
    }

    pub fn ahash_levels_maybe_owned(&self, extra: Option<AHashMap<String, Level>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn ahash_levels_maybe_lent(&self, extra: Option<&AHashMap<String, Level>>) -> u32 {
        extra.map_or(0, |map| map.len() as u32)
    }

    pub fn cow_level_lists_owned(&self, extra: AHashMap<Cow<str>, Vec<Level>>) -> u32 {
        extra.len() as u32
    }

    pub fn cow_level_lists_lent(&self, extra: &AHashMap<Cow<str>, Vec<Level>>) -> u32 {
        extra.len() as u32
    }

    pub fn tags_owned(&self, extra: HashMap<String, Tag>) -> u32 {
        extra.len() as u32
    }

    pub fn tags_lent(&self, extra: &HashMap<String, Tag>) -> u32 {
        extra.len() as u32
    }
}

pub fn free_levels_owned(extra: HashMap<String, Level>) -> u32 {
    extra.len() as u32
}

pub fn free_levels_lent(extra: &HashMap<String, Level>) -> u32 {
    extra.len() as u32
}

pub fn free_levels_maybe_owned(extra: Option<HashMap<String, Level>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_levels_maybe_lent(extra: Option<&HashMap<String, Level>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_level_lists_owned(extra: HashMap<String, Vec<Level>>) -> u32 {
    extra.len() as u32
}

pub fn free_level_lists_lent(extra: &HashMap<String, Vec<Level>>) -> u32 {
    extra.len() as u32
}

pub fn free_level_lists_maybe_owned(extra: Option<HashMap<String, Vec<Level>>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_level_lists_maybe_lent(extra: Option<&HashMap<String, Vec<Level>>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_levels_owned(extra: AHashMap<String, Level>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_levels_lent(extra: &AHashMap<String, Level>) -> u32 {
    extra.len() as u32
}

pub fn free_ahash_levels_maybe_owned(extra: Option<AHashMap<String, Level>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_ahash_levels_maybe_lent(extra: Option<&AHashMap<String, Level>>) -> u32 {
    extra.map_or(0, |map| map.len() as u32)
}

pub fn free_cow_level_lists_owned(extra: AHashMap<Cow<str>, Vec<Level>>) -> u32 {
    extra.len() as u32
}

pub fn free_cow_level_lists_lent(extra: &AHashMap<Cow<str>, Vec<Level>>) -> u32 {
    extra.len() as u32
}

pub fn free_tags_owned(extra: HashMap<String, Tag>) -> u32 {
    extra.len() as u32
}

pub fn free_tags_lent(extra: &HashMap<String, Tag>) -> u32 {
    extra.len() as u32
}
