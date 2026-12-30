use std::collections::HashMap;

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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub retries: HashMap<String, Retry>,
    pub optional: Option<HashMap<String, Retry>>,
    pub grouped: HashMap<String, Vec<Retry>>,
    pub modes: HashMap<String, Mode>,
}

pub fn total(options: Options) -> u32 {
    let attempts = |retry: &Retry| retry.attempts;
    options.retries.values().map(attempts).sum::<u32>()
        + 10 * options.optional.iter().flat_map(HashMap::values).map(attempts).sum::<u32>()
        + 100 * options.grouped.values().flatten().map(attempts).sum::<u32>()
        + 10000 * options.modes.values().filter(|mode| matches!(mode, Mode::Slow)).count() as u32
}
