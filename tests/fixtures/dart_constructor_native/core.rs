use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Slow,
    #[default]
    Fast,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inner {
    pub label: String,
    pub size: u32,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            label: "inner".to_string(),
            size: 2,
        }
    }
}

/// Every field has a Dart constant, so the constructor takes no arguments.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub retries: u32,
    pub workers: usize,
    pub name: String,
    pub ratio: f64,
    pub enabled: bool,
    pub mode: Mode,
    pub inner: Inner,
    pub tags: Vec<String>,
    pub flags: Vec<bool>,
    pub nickname: Option<String>,
    pub title: Option<String>,
    pub timeout: Duration,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            retries: 3,
            workers: 4,
            name: "x".to_string(),
            ratio: 1.5,
            enabled: true,
            mode: Mode::Fast,
            inner: Inner::default(),
            tags: vec!["a".to_string()],
            flags: vec![true],
            nickname: None,
            title: Some("t".to_string()),
            timeout: Duration::from_millis(250),
        }
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub max_items: usize,
    pub max_depth: Option<usize>,
    pub shards: Vec<usize>,
    pub timeout: Duration,
    pub max_bytes: u64,
    pub narrow: u32,
    pub tiny: u8,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Job {
    pub limits: Limits,
}

pub fn is_default_settings(settings: Settings) -> bool {
    settings == Settings::default()
}

pub fn describe_limits(limits: Limits) -> String {
    format!(
        "{} {:?} {:?} {} {} {} {}",
        limits.max_items,
        limits.max_depth,
        limits.shards,
        limits.timeout.as_millis(),
        limits.max_bytes,
        limits.narrow,
        limits.tiny
    )
}

pub fn describe_job(job: Job) -> String {
    describe_limits(job.limits)
}

pub fn echo_count(count: usize) -> String {
    count.to_string()
}

pub fn echo_narrow(narrow: u32) -> String {
    narrow.to_string()
}

pub fn echo_wide(wide: u64) -> String {
    wide.to_string()
}

pub fn echo_wait(wait: Duration) -> String {
    wait.as_millis().to_string()
}

pub fn echo_borrowed_wait(wait: &Duration) -> String {
    wait.as_millis().to_string()
}

pub fn echo_optional_wait(wait: Option<Duration>) -> String {
    format!("{:?}", wait.map(|wait| wait.as_millis()))
}

pub fn echo_waits(waits: Vec<Duration>) -> String {
    format!("{:?}", waits.iter().map(Duration::as_millis).collect::<Vec<_>>())
}

pub fn echo_borrowed_waits(waits: &[Duration]) -> String {
    format!("{:?}", waits.iter().map(Duration::as_millis).collect::<Vec<_>>())
}

pub fn twice(wait: Duration) -> Duration {
    wait * 2
}

pub async fn twice_later(wait: Duration) -> Duration {
    wait * 2
}

pub fn checked_twice(wait: Duration) -> Result<Duration, String> {
    Ok(wait * 2)
}

pub fn maybe_twice(wait: Option<Duration>) -> Option<Duration> {
    wait.map(|wait| wait * 2)
}

pub fn each_twice(waits: Vec<Duration>) -> Vec<Duration> {
    waits.into_iter().map(|wait| wait * 2).collect()
}

pub struct Stopwatch {
    lap: Duration,
}

impl Stopwatch {
    pub fn lap(&self) -> Duration {
        self.lap
    }
    pub fn lap_after(&self, extra: Duration) -> Duration {
        self.lap + extra
    }
    pub fn maybe_lap(&self) -> Option<Duration> {
        Some(self.lap)
    }
    pub fn laps(&self) -> Vec<Duration> {
        vec![self.lap, self.lap * 2]
    }
}

pub fn open_stopwatch() -> Stopwatch {
    Stopwatch {
        lap: Duration::from_millis(5),
    }
}
