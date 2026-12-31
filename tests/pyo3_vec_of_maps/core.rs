use std::collections::HashMap;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Retry {
    pub attempts: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub listed: Vec<HashMap<String, Retry>>,
    pub optional: Option<Vec<HashMap<String, Retry>>>,
}

pub fn total(options: Options) -> u32 {
    let listed = options.listed.iter().flat_map(HashMap::values);
    let optional = options.optional.iter().flatten().flat_map(HashMap::values);
    listed.map(|retry| retry.attempts).sum::<u32>() + 10 * optional.map(|retry| retry.attempts).sum::<u32>()
}

/// Only returned, so the Python package publishes it as the native class.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub rows: Vec<HashMap<String, Retry>>,
    pub extra: Option<Vec<HashMap<String, Retry>>>,
}

pub fn make() -> Report {
    let map = HashMap::from([("a".to_string(), Retry { attempts: 3 })]);
    Report {
        rows: vec![map.clone()],
        extra: Some(vec![map]),
    }
}
