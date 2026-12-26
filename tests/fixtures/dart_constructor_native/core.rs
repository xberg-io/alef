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

/// Not a literal the extractor can read, so only Rust knows the value.
fn host_name() -> String {
    "ho".repeat(2)
}

/// No field has a Dart constant every platform accepts, or only Rust knows the value.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Computed {
    /// Size of the final output.
    pub limit: u64,
    pub huge: u64,
    pub wide: i64,
    pub maybe: Option<u64>,
    pub depth: Option<u32>,
    pub magic: Vec<u8>,
    pub blank: Vec<u8>,
    pub ids: Vec<u32>,
    pub spare: Vec<u32>,
    pub weights: Vec<f64>,
    pub host: String,
    pub label: Option<String>,
    pub scale: Option<f64>,
    pub names: Option<Vec<String>>,
    pub nested: Inner,
}

impl Default for Computed {
    fn default() -> Self {
        Self {
            limit: 10,
            huge: 9_007_199_254_740_995,
            wide: 9_007_199_254_740_995,
            maybe: Some(7),
            depth: Some(5),
            magic: vec![1, 2],
            blank: Vec::new(),
            ids: vec![3, 4],
            spare: Vec::new(),
            weights: vec![0.5],
            host: host_name(),
            label: Some(host_name()),
            scale: Some(f64::from(host_name().len() as u32)),
            names: Some(vec![host_name()]),
            nested: Inner::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Wrapper {
    pub computed: Computed,
    pub settings: Settings,
}

pub fn is_default_computed(computed: Computed) -> bool {
    computed == Computed::default()
}

pub fn is_default_wrapper(wrapper: Wrapper) -> bool {
    wrapper == Wrapper::default()
}

pub fn describe_optionals(computed: Computed) -> String {
    format!("{:?} {:?} {:?}", computed.maybe, computed.depth, computed.label)
}

pub fn describe_scaled(computed: Computed) -> String {
    format!("{:?} {:?}", computed.scale, computed.names)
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

pub fn echo_optional_wide(wide: Option<u64>) -> String {
    format!("{wide:?}")
}

pub fn echo_sparse(sizes: Vec<Option<u64>>) -> String {
    format!("{sizes:?}")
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

/// Numbers the facade converts at the bridge boundary, in every position it has.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TallyConfig {
    pub start: u32,
    pub offset: i64,
    pub step: Duration,
    pub marks: Vec<u32>,
    pub wide_marks: Vec<u64>,
}

impl Default for TallyConfig {
    fn default() -> Self {
        Self {
            start: 1,
            offset: -2,
            step: Duration::from_millis(3),
            marks: vec![4],
            wide_marks: vec![5],
        }
    }
}

pub fn describe_tally(config: TallyConfig) -> String {
    format!("{config:?}")
}

pub fn count_of(values: Vec<String>) -> u32 {
    values.len() as u32
}

pub fn next_count(count: Option<usize>) -> Option<usize> {
    count.map(|count| count + 1)
}

pub fn echo_tallies(tallies: std::collections::HashMap<String, u32>) -> std::collections::HashMap<String, u32> {
    tallies
}

pub fn echo_gaps(gaps: Vec<Option<u32>>) -> Vec<Option<u32>> {
    gaps
}

pub fn sorted_tallies(tallies: &std::collections::BTreeMap<String, u32>) -> std::collections::BTreeMap<String, u32> {
    tallies.clone()
}

pub fn maybe_tallies(
    tallies: Option<std::collections::HashMap<u32, Vec<usize>>>,
) -> Option<std::collections::HashMap<u32, Vec<usize>>> {
    tallies
}

pub fn borrowed_gaps(gaps: &[Option<u32>]) -> Vec<Option<u32>> {
    gaps.to_vec()
}

pub fn echo_rows(rows: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    rows
}

pub fn checked_gaps(gaps: Option<Vec<Option<i32>>>) -> Result<Option<Vec<Option<i32>>>, String> {
    Ok(gaps)
}

pub struct Counter {
    seen: Vec<u32>,
}

impl Counter {
    pub fn seen(&self) -> &[u32] {
        &self.seen
    }
    pub fn last(&self) -> Option<usize> {
        self.seen.len().checked_sub(1)
    }
    pub fn add(&self, gaps: Vec<Option<u32>>) -> std::collections::HashMap<String, u32> {
        let total = gaps.into_iter().flatten().sum();
        std::collections::HashMap::from([("total".to_string(), total)])
    }
    pub fn merge(tallies: std::collections::HashMap<String, u32>) -> Vec<Option<u32>> {
        tallies.into_values().map(Some).collect()
    }
}

pub fn open_counter() -> Counter {
    Counter { seen: vec![7] }
}
