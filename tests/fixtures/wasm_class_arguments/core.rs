#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Slow,
    #[default]
    Fast,
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inner {
    pub label: String,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            label: "inner".to_string(),
        }
    }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub retries: u32,
    pub name: String,
    pub enabled: bool,
    pub ratio: f64,
    pub mode: Mode,
    pub inner: Inner,
    pub tags: Vec<String>,
    pub nickname: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            retries: 3,
            name: "x".to_string(),
            enabled: true,
            ratio: 1.5,
            mode: Mode::Fast,
            inner: Inner::default(),
            tags: vec!["a".to_string()],
            nickname: Some("n".to_string()),
        }
    }
}

#[derive(Clone)]
pub struct Engine {
    bias: u32,
}

impl Engine {
    pub fn run(&self, settings: Settings) -> u32 {
        self.bias + settings.retries
    }
}

pub fn create_engine(bias: u32) -> Engine {
    Engine { bias }
}

pub fn describe(settings: Settings) -> String {
    format!("{} {}", settings.retries, settings.inner.label)
}

pub fn describe_optional(settings: Option<Settings>) -> String {
    settings.map_or_else(|| "none".to_string(), describe)
}

pub fn engine_bias(engine: Option<&Engine>) -> u32 {
    engine.map_or(0, |engine| engine.bias)
}

pub fn is_default_settings(settings: Settings) -> bool {
    settings == Settings::default()
}
