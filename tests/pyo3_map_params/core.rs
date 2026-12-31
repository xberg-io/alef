use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use ahash::AHashMap;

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

pub fn tally(limit: Option<u32>, counts: &HashMap<String, u32>) -> u32 {
    counts.values().sum::<u32>().min(limit.unwrap_or(u32::MAX))
}

pub fn tally_ordered(limit: Option<u32>, counts: &BTreeMap<String, u32>) -> u32 {
    counts.values().sum::<u32>().min(limit.unwrap_or(u32::MAX))
}

pub fn tally_owned(limit: Option<u32>, counts: BTreeMap<String, u32>) -> u32 {
    counts.into_values().sum::<u32>().min(limit.unwrap_or(u32::MAX))
}

pub fn tally_maybe(counts: Option<&BTreeMap<String, u32>>) -> u32 {
    counts.map_or(0, |counts| counts.values().sum())
}

pub fn tally_beside(limit: Option<u32>, counts: &BTreeMap<String, u32>, retry: Retry) -> u32 {
    tally_ordered(limit, counts) + retry.attempts
}

pub fn tally_hashed(counts: &AHashMap<String, u32>) -> u32 {
    counts.values().sum()
}

pub fn tally_hashed_owned(counts: AHashMap<String, u32>) -> u32 {
    counts.into_values().sum()
}

pub fn tally_hashed_maybe(counts: Option<&AHashMap<String, u32>>) -> u32 {
    counts.map_or(0, |counts| counts.values().sum())
}

pub fn tally_hashed_after(limit: Option<u32>, counts: AHashMap<String, u32>) -> u32 {
    counts.into_values().sum::<u32>().min(limit.unwrap_or(u32::MAX))
}

pub fn tally_interned(counts: &AHashMap<Cow<'static, str>, u32>) -> u32 {
    counts.values().sum()
}

pub fn count_hashed(retries: &AHashMap<String, Retry>) -> u32 {
    sum(retries.values())
}

pub fn count_interned(retries: HashMap<Cow<'static, str>, Retry>) -> u32 {
    sum(retries.values())
}
