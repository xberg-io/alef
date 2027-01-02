use std::collections::HashMap;

pub fn count_letters(counts: HashMap<char, u64>) -> u64 {
    counts.len() as u64
}

pub fn name_letters(names: HashMap<char, String>) -> u64 {
    names.len() as u64
}

pub fn mark_words(marks: HashMap<String, char>) -> u64 {
    marks.len() as u64
}

pub fn pair_letters(pairs: HashMap<char, char>) -> u64 {
    pairs.len() as u64
}

pub fn count_maybe_letters(counts: Option<HashMap<char, u64>>) -> u64 {
    counts.map_or(0, |counts| counts.len() as u64)
}

pub fn count_documents(documents: HashMap<String, serde_json::Value>) -> u64 {
    documents.len() as u64
}
