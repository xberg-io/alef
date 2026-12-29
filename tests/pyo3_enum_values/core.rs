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
