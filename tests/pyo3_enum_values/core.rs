#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Revision {
    pub number: u32,
}

impl Revision {
    pub fn value(&self) -> u32 {
        self.number
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Key {
    pub id: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Version {
    pub major: u32,
    pub rc: Option<u32>,
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.rc.unwrap_or(u32::MAX)).cmp(&(other.major, other.rc.unwrap_or(u32::MAX)))
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Plain {
    pub id: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Backend {
    Cpu,
    Cuda { threads: u32 },
}

impl Backend {
    pub fn threads(&self) -> u32 {
        match self {
            Self::Cpu => 1,
            Self::Cuda { threads } => *threads,
        }
    }

    pub fn label(&self) -> Option<&'static str> {
        match self {
            Self::Cpu => None,
            Self::Cuda { .. } => Some("cuda"),
        }
    }

    pub fn scaled(&self, factor: u32) -> Self {
        match self {
            Self::Cpu => Self::Cpu,
            Self::Cuda { threads } => Self::Cuda {
                threads: threads * factor,
            },
        }
    }

    pub fn into_threads(self) -> u32 {
        self.threads()
    }

    pub fn fastest() -> Self {
        Self::Cuda { threads: 64 }
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Message {
    Text(Revision),
    Image(Revision),
}

impl Message {
    pub fn value(&self) -> u32 {
        match self {
            Self::Text(r) | Self::Image(r) => r.number,
        }
    }
}

/// Not `Clone`: the wrapper shares the core value.
#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Source {
    Stdin,
    Path { name: String },
}

impl Source {
    pub fn describe(&self, prefix: &str) -> String {
        match self {
            Self::Stdin => format!("{prefix}-"),
            Self::Path { name } => format!("{prefix}{name}"),
        }
    }

    pub fn parts(&self) -> Vec<String> {
        vec![self.describe("")]
    }

    /// Takes the name of the `path` constructor, which keeps it.
    pub fn path(&self) -> u32 {
        0
    }
}

/// Opaque: compared through the core value it holds.
#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Token {
    secret: u32,
}

impl Token {
    pub fn reveal(&self) -> u32 {
        self.secret
    }
}

pub fn make_token(secret: u32) -> Token {
    Token { secret }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Release {
    pub version: Version,
    pub tags: Vec<String>,
    pub weight: Option<f64>,
}

pub fn make_release(major: u32, weight: f64) -> Release {
    Release {
        version: Version { major, rc: None },
        tags: vec!["a".to_string()],
        weight: Some(weight),
    }
}

/// The private field would be lost when rebuilding, so it keeps identity equality.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Partial {
    pub id: u32,
    nonce: u32,
}

pub fn make_partial(id: u32) -> Partial {
    Partial { id, nonce: id }
}

pub fn is_cpu(backend: Backend) -> bool {
    matches!(backend, Backend::Cpu)
}

pub fn make_key(id: u32) -> Key {
    Key { id }
}

pub fn make_version(major: u32, rc: Option<u32>) -> Version {
    Version { major, rc }
}

pub fn make_plain(id: u32) -> Plain {
    Plain { id }
}

/// Every method shape the wrapper claims to bind, beside the ones it must leave out.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Shapes {
    Empty,
    Sized { size: u32 },
}

impl Shapes {
    pub fn takes_scalars(&self, a: bool, b: i64, c: f64, d: usize) -> f64 {
        f64::from(u8::from(a)) + b as f64 + c + d as f64
    }

    pub fn takes_text(&self, owned: String, borrowed: &str) -> String {
        format!("{owned}{borrowed}")
    }

    pub fn takes_options(&self, a: Option<u32>, b: Option<String>, c: Option<&str>) -> u32 {
        a.unwrap_or(0) + u32::from(b.is_some()) + u32::from(c.is_some())
    }

    pub fn takes_lists(&self, numbers: Vec<u32>, words: Vec<String>) -> usize {
        numbers.len() + words.len()
    }

    pub fn returns_static(&self) -> &'static str {
        "static"
    }

    pub fn returns_numbers(self) -> Vec<u32> {
        vec![1]
    }

    pub fn returns_bytes(&self) -> Vec<u8> {
        vec![2]
    }

    pub fn returns_option(&self) -> Option<u32> {
        Some(3)
    }

    pub fn returns_result(&self, fail: bool) -> Result<u32, String> {
        if fail { Err("failed".to_string()) } else { Ok(4) }
    }

    pub fn returns_record(&self) -> Option<Revision> {
        Some(Revision { number: 5 })
    }

    pub fn returns_records(&self) -> Vec<Revision> {
        vec![Revision { number: 6 }]
    }

    pub fn takes_byte_slice(&self, bytes: &[u8]) -> usize {
        bytes.len()
    }

    pub fn returns_borrowed(&self) -> Option<&'static Revision> {
        Some(&Revision { number: 11 })
    }

    pub fn returns_cow(&self) -> std::borrow::Cow<'static, str> {
        "cow".into()
    }

    pub fn returns_words(&self) -> Vec<&'static str> {
        Vec::new()
    }

    pub fn returns_borrowed_vec(&self) -> Option<&'static [u32]> {
        None
    }

    pub fn returns_slice(&self) -> &[u32] {
        &[]
    }

    pub fn returns_char(&self) -> char {
        'a'
    }

    pub fn takes_char(&self, _letter: char) {}

    pub fn takes_borrowed_words(&self, words: Vec<&str>) -> usize {
        words.len()
    }

    pub fn takes_slice(&self, numbers: &[u32]) -> usize {
        numbers.len()
    }

    pub fn returns_box(&self) -> Box<Self> {
        Box::new(self.clone())
    }

    pub fn takes_mutable(&self, numbers: &mut Vec<u32>) {
        numbers.clear();
    }

    /// # Safety
    /// Nothing is required.
    pub unsafe fn dangerous(&self) -> u32 {
        7
    }

    pub fn takes_py(&self, py: u32) -> u32 {
        py
    }

    pub fn boxed_receiver(self: Box<Self>) -> u32 {
        8
    }
}

/// Implemented in a private module, which extraction does not walk for items.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Hidden {
    pub id: u32,
}

mod hidden_impls {
    impl PartialEq for super::Hidden {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }
}

pub fn make_hidden(id: u32) -> Hidden {
    Hidden { id }
}

/// Compares and has `extra()` only with the feature, which this build leaves off.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Gated {
    pub id: u32,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum GatedEnum {
    Off,
    Level { level: u32 },
}

pub fn make_gated(id: u32) -> Gated {
    Gated { id }
}

#[cfg(feature = "extra")]
pub mod gated_public {
    impl PartialEq for super::Gated {
        fn eq(&self, other: &Self) -> bool {
            self.id == other.id
        }
    }

    impl super::GatedEnum {
        pub fn extra(&self) -> u32 {
            9
        }
    }
}

#[cfg(feature = "extra")]
mod gated_private {
    impl PartialEq for super::GatedEnum {
        fn eq(&self, _other: &Self) -> bool {
            true
        }
    }
}

/// Fieldless, with a hand-written equality and order that differ from the discriminants.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Level {
    High,
    Low,
    Minimum,
}

impl Level {
    fn rank(self) -> u32 {
        match self {
            Self::High => 2,
            Self::Low | Self::Minimum => 1,
        }
    }

    pub fn weight(&self) -> u32 {
        self.rank() * 10
    }

    pub fn raise(&mut self) {
        *self = Self::High;
    }

    pub fn lowest() -> Self {
        Self::Minimum
    }

    pub async fn later(self) -> u32 {
        self.rank()
    }
}

impl PartialEq for Level {
    fn eq(&self, other: &Self) -> bool {
        self.rank() == other.rank()
    }
}

impl PartialOrd for Level {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        self.rank().partial_cmp(&other.rank())
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Job {
    Idle,
    Busy { count: u32 },
}

impl Job {
    pub fn count(&self) -> u32 {
        match self {
            Self::Idle => 0,
            Self::Busy { count } => *count,
        }
    }

    pub fn add(&mut self, extra: u32) {
        *self = Self::Busy {
            count: self.count() + extra,
        };
    }

    pub fn try_add(&mut self, extra: u32) -> Result<(), String> {
        if extra == 0 {
            return Err("nothing to add".to_string());
        }
        self.add(extra);
        Ok(())
    }

    pub async fn count_later(&self, extra: u32) -> u32 {
        self.count() + extra
    }

    pub async fn checked_later(self, fail: bool) -> Result<Job, String> {
        if fail {
            Err("failed later".to_string())
        } else {
            Ok(self)
        }
    }

    pub async fn add_later(&mut self, extra: u32) {
        self.add(extra);
    }

    pub async fn spawn(count: u32) -> Self {
        Self::Busy { count }
    }

    pub fn with_revision(&self, revision: &Revision) -> u32 {
        self.count() + revision.number
    }

    pub fn with_revisions(&self, revisions: Vec<Revision>) -> u32 {
        revisions.iter().map(|r| r.number).sum()
    }

    pub fn with_optional_revision(&self, revision: Option<Revision>) -> u32 {
        revision.map_or(0, |r| r.number)
    }

    pub fn with_level(&self, level: Level) -> u32 {
        level.weight()
    }

    pub fn with_job(&self, other: &Job) -> u32 {
        self.count() + other.count()
    }

    pub fn with_token(&self, token: &Token) -> u32 {
        token.reveal()
    }

    pub fn with_map(&self, entries: std::collections::BTreeMap<String, u32>) -> String {
        entries.iter().map(|(k, v)| format!("{k}={v};")).collect()
    }

    pub fn with_hash_map(&self, entries: &std::collections::HashMap<String, u32>) -> u32 {
        entries.values().sum()
    }

    pub fn with_path(&self, path: &std::path::Path) -> String {
        path.display().to_string()
    }

    pub fn with_path_buf(&self, path: Option<std::path::PathBuf>) -> bool {
        path.is_some()
    }

    pub fn with_json(&self, value: serde_json::Value) -> String {
        value["name"].to_string()
    }

    pub fn with_char(&self, letter: char) -> char {
        letter.to_ascii_uppercase()
    }

    pub fn after_optional(&self, first: Option<u32>, second: u32) -> u32 {
        first.unwrap_or(0) + second
    }

    pub fn as_map(&self) -> std::collections::BTreeMap<String, u32> {
        [("b".to_string(), 2), ("a".to_string(), self.count())].into()
    }

    pub fn as_path(&self) -> std::path::PathBuf {
        std::path::PathBuf::from("jobs")
    }

    pub fn as_json(&self) -> serde_json::Value {
        serde_json::json!({ "count": self.count() })
    }

    pub fn opt_slice(&self, numbers: Option<&[u32]>, words: Option<&[String]>) -> usize {
        numbers.map_or(0, <[u32]>::len) + words.map_or(0, <[String]>::len)
    }

    pub fn opt_vec(&self, numbers: Option<Vec<u32>>) -> usize {
        numbers.map_or(0, |n| n.len())
    }

    pub fn borrowed_structs(&self, revisions: &[Revision], last: Option<&Revision>) -> u32 {
        revisions.iter().chain(last).map(|r| r.number).sum()
    }

    pub fn borrowed_level(&self, level: &Level, other: Option<Level>) -> u32 {
        level.weight() + other.map_or(0, |l| l.weight())
    }

    pub fn borrowed_optionals(
        &self,
        path: Option<&std::path::Path>,
        value: Option<serde_json::Value>,
        entries: Option<&std::collections::HashMap<String, u32>>,
        job: Option<&Job>,
    ) -> usize {
        usize::from(path.is_some())
            + usize::from(value.is_some())
            + entries.map_or(0, |e| e.len())
            + job.map_or(0, |j| j.count() as usize)
    }

    pub fn letters(&self, letters: Vec<char>, more: &[char], last: Option<char>) -> String {
        letters.into_iter().chain(more.iter().copied()).chain(last).collect()
    }

    pub fn maybe_map(&self) -> Option<std::collections::BTreeMap<u32, String>> {
        Some([(1, "a".to_string())].into())
    }

    pub fn borrowed_map(&self) -> &'static std::collections::BTreeMap<u32, u32> {
        static MAP: std::sync::LazyLock<std::collections::BTreeMap<u32, u32>> =
            std::sync::LazyLock::new(|| [(1, 2)].into());
        &MAP
    }

    pub fn maybe_path(&self, fail: bool) -> Result<Option<std::path::PathBuf>, String> {
        if fail { Err("no path".to_string()) } else { Ok(None) }
    }

    pub fn revisions(&self) -> Vec<Revision> {
        vec![Revision { number: self.count() }]
    }

    pub async fn path_later(&self, name: String) -> std::path::PathBuf {
        std::path::PathBuf::from(name)
    }

    pub async fn json_later(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!(1))
    }

    pub async fn unit_later(&self, revision: &Revision) -> Result<(), String> {
        if revision.number == 0 {
            Err("zero".to_string())
        } else {
            Ok(())
        }
    }

    pub fn static_path() -> std::path::PathBuf {
        std::path::PathBuf::from("s")
    }

    pub fn borrowed_token(&self, token: Option<&Token>) -> u32 {
        token.map_or(0, Token::reveal)
    }

    pub fn borrowed_ticket(&self, ticket: Option<&Ticket>) -> u32 {
        ticket.map_or(0, Ticket::number)
    }

    pub fn borrowed_badges(&self, badges: &[Badge]) -> u32 {
        badges.iter().map(Badge::level).sum()
    }

    pub fn optional_badges(&self, badges: Option<&[Badge]>) -> usize {
        badges.map_or(0, <[Badge]>::len)
    }

    /// Unbound: `Token` cannot be copied into a slice.
    pub fn token_slice(&self, tokens: &[Token]) -> usize {
        tokens.len()
    }

    /// Unbound: `Ticket` cannot be copied into a slice.
    pub fn ticket_slice(&self, tickets: &[Ticket]) -> usize {
        tickets.len()
    }

    pub fn with_limit(&self, limit: &Limit) -> u32 {
        self.count() + limit.size
    }

    pub fn limit(&self) -> Limit {
        Limit { size: self.count() }
    }

    pub fn level(&self) -> Level {
        Level::Low
    }
}

/// Settings a caller builds from the public `@dataclass`.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct Limit {
    pub size: u32,
}

/// Compares by `size` alone, so equality is coarser than the dataclass fields.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Window {
    pub size: u32,
    pub label: String,
}

impl PartialEq for Window {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
    }
}

pub fn use_limit(limit: Limit) -> u32 {
    limit.size
}

pub fn use_window(window: Window) -> u32 {
    window.size
}

/// Ordered and fieldless with no methods, so only the comparisons need the conversion.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Priority {
    Minor,
    Major,
}

/// Comparable only with the feature.
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "extra", derive(PartialEq, PartialOrd))]
pub enum Tier {
    Free,
    Paid,
}

/// A data enum that is not `Clone`.
pub enum Ticket {
    Open(Revision),
    Closed(Revision),
}

impl Ticket {
    pub fn number(&self) -> u32 {
        match self {
            Self::Open(revision) | Self::Closed(revision) => revision.number,
        }
    }
}

/// Opaque and `Clone`, so a slice of them can be copied out.
#[derive(Clone)]
pub struct Badge {
    level: u32,
}

impl Badge {
    pub fn level(&self) -> u32 {
        self.level
    }
}

pub fn make_badge(level: u32) -> Badge {
    Badge { level }
}

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Retry {
    pub attempts: Option<u32>,
}

impl Default for Retry {
    fn default() -> Self {
        Self { attempts: Some(3) }
    }
}

/// Reaches a non-`None` `Option` default only through a map.
#[derive(Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Policy {
    pub rules: std::collections::BTreeMap<String, Retry>,
}

pub fn use_policy(policy: Policy) -> usize {
    policy.rules.len()
}
