use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Retry {
    pub attempts: u32,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Fast,
    Slow,
}

fn sum<'a>(retries: impl Iterator<Item = &'a Retry>) -> u32 {
    retries.map(|retry| retry.attempts).sum()
}

pub fn count(retries: HashMap<String, Retry>) -> u32 {
    sum(retries.values())
}

pub fn count_ordered(retries: BTreeMap<String, Retry>) -> u32 {
    sum(retries.values())
}

pub fn count_borrowed(retries: &HashMap<String, Retry>) -> u32 {
    sum(retries.values())
}

pub fn count_optional(retries: Option<HashMap<String, Retry>>) -> u32 {
    retries.map_or(0, |retries| sum(retries.values()))
}

pub async fn count_later(retries: HashMap<String, Retry>) -> u32 {
    sum(retries.values())
}

pub fn count_slow(modes: HashMap<String, Mode>) -> u32 {
    modes.values().filter(|mode| matches!(mode, Mode::Slow)).count() as u32
}

pub fn count_after(limit: Option<u32>, retries: HashMap<String, Retry>) -> u32 {
    sum(retries.values()).min(limit.unwrap_or(u32::MAX))
}
