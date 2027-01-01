use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

#[derive(Debug)]
pub struct SampleError(pub String);

impl std::fmt::Display for SampleError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for SampleError {}

#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Fast,
    Careful,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Circle { radius: u32 },
    Named { label: String, extra: serde_json::Value },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Loose {
    Text(String),
    Number(u32),
}

pub fn loosen(text: String) -> Loose {
    Loose::Text(text)
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub size: u64,
    pub mode: Mode,
    pub tags: HashMap<Mode, String>,
    pub ordered: BTreeMap<String, u32>,
    pub value: serde_json::Value,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Report {
    pub text: String,
    pub shape: Shape,
}

pub fn join(prefix: Option<String>, name: String, mode: Mode, settings: Settings, size: u64) -> String {
    let _ = (prefix, mode, settings, size);
    name
}

pub fn join_lists(prefix: Option<String>, names: Vec<String>, settings: &Settings) -> Result<u32, SampleError> {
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
    /// Panics while the handle is locked, which poisons the lock.
    pub fn explode(&mut self) {
        panic!("the core panicked");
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

pub struct Shared {
    pub state: Arc<Mutex<Settings>>,
}

pub fn peek(counter: &Counter) -> u32 {
    counter.hits
}

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> String;
    fn initialize(&self) -> Result<(), SampleError>;
    fn shutdown(&self) -> Result<(), SampleError>;
}

#[async_trait::async_trait]
pub trait Processor: Plugin {
    fn kind(&self) -> Mode;
    fn priority(&self) -> i32 {
        0
    }
    fn describe(&self, report: &Report) -> Result<String, SampleError>;
    fn revise(&self, settings: &mut Settings) -> Result<(), SampleError> {
        let _ = settings;
        Ok(())
    }
    async fn process(&self, input: String, settings: &Settings) -> Result<Report, SampleError>;
}

/// The registry the generated registration functions write to.
pub struct Registry;

impl Registry {
    pub fn write(&self) -> Registry {
        Registry
    }

    pub fn register(&mut self, processor: Arc<dyn Processor>) -> Result<(), SampleError> {
        register_processor(processor)
    }
}

pub fn registry() -> Registry {
    Registry
}

pub fn register_processor(processor: Arc<dyn Processor>) -> Result<(), SampleError> {
    let _ = processor;
    Ok(())
}

pub fn unregister_processor(name: &str) -> Result<(), SampleError> {
    let _ = name;
    Ok(())
}

pub fn clear_processors() -> Result<(), SampleError> {
    Ok(())
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum VisitResult {
    #[default]
    Continue,
    Skip,
    Custom(String),
}

pub struct NodeContext {
    pub tag: String,
    pub depth: u32,
    pub namespace: Option<String>,
    pub attributes: HashMap<String, String>,
}

pub trait Visitor: std::fmt::Debug {
    fn visit_text(&mut self, ctx: &NodeContext, text: &str) -> VisitResult {
        let _ = (ctx, text);
        VisitResult::Continue
    }
}

pub type VisitorHandle = Arc<Mutex<dyn Visitor + Send>>;

#[derive(Default, Clone)]
pub struct RenderOptions {
    pub visitor: Option<VisitorHandle>,
    pub width: u32,
}

pub fn render(input: String, options: Option<RenderOptions>) -> Result<String, SampleError> {
    let _ = options;
    Ok(input)
}
