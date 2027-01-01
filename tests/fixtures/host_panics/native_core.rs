use std::collections::BTreeMap;

#[derive(Debug)]
pub struct SampleError(pub String);

impl std::fmt::Display for SampleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SampleError {}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Fast,
    Careful,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Circle { radius: u32 },
    Named { label: String },
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub size: u64,
    pub mode: Mode,
    pub ordered: BTreeMap<String, u32>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub text: String,
    pub shape: Shape,
}

pub fn join(settings: Settings, prefix: Option<String>, name: String, mode: Mode, size: u64) -> String {
    let _ = (prefix, mode, settings, size);
    name
}

pub fn join_lists(settings: &Settings, prefix: Option<String>, names: Vec<String>) -> Result<u32, SampleError> {
    let _ = (prefix, settings);
    Ok(names.len() as u32)
}

pub async fn join_later(prefix: Option<String>, name: String, size: u64) -> String {
    let _ = (prefix, size);
    name
}

/// Needs more stack than a Tokio worker's default 2 MiB.
pub async fn deepest() -> u32 {
    let buffer = std::hint::black_box([1_u8; 4 * 1024 * 1024]);
    u32::from(buffer[buffer.len() - 1])
}

pub async fn try_later(name: String) -> Result<String, SampleError> {
    Ok(name)
}

pub fn describe(shape: Shape) -> Report {
    Report {
        text: String::new(),
        shape,
    }
}

#[derive(Clone)]
pub struct Counter {
    hits: u32,
}

impl Counter {
    pub fn new() -> Counter {
        Counter { hits: 0 }
    }
    pub async fn add(&mut self) -> u32 {
        self.hits
    }
    pub fn current(&self) -> u32 {
        self.hits
    }
    pub fn bump(&mut self, by: Option<u32>, label: String) -> u32 {
        let _ = (by, label);
        self.hits
    }
    pub fn absorb(&mut self, other: &Counter) {
        self.hits += other.hits;
    }
    pub async fn absorb_later(&mut self, other: &Counter) -> u32 {
        self.hits + other.hits
    }
}

pub fn open_counter() -> Counter {
    Counter::new()
}

pub fn peek(counter: &Counter) -> u32 {
    counter.hits
}
