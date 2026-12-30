use std::collections::HashMap;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Retry {
    pub attempts: u32,
}

/// Holds a dataclass itself, so the conversion has to reach inside it.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    pub retry: Retry,
}

/// Returned by `defaults`, so the Python package publishes it as the native class.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub retry: Retry,
    pub policy: Policy,
    pub maybe: Option<Retry>,
    pub listed: Vec<Retry>,
    pub named: HashMap<String, Retry>,
}

pub fn defaults() -> Options {
    Options::default()
}

pub fn total(options: Options) -> u32 {
    let listed: u32 = options.listed.iter().map(|retry| retry.attempts).sum();
    let named: u32 = options.named.values().map(|retry| retry.attempts).sum();
    options.retry.attempts
        + 10 * options.policy.retry.attempts
        + 100 * options.maybe.map_or(0, |retry| retry.attempts)
        + 1000 * listed
        + 10000 * named
}
