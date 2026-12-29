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
