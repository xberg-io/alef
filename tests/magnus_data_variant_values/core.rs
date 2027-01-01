use std::collections::HashMap;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Level {
    LowPower,
    HighPower,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub max_uses: u32,
}

/// No `Default`, so reading it back without the skipped field relies on the field's own default. ~keep
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub id: u32,
    #[serde(skip)]
    pub token: String,
    #[serde(default, skip_serializing)]
    pub nonce: String,
}

/// Core cannot read its own output back: `secret` is required on input and never written. ~keep
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Login {
    pub id: u32,
    #[serde(skip_serializing)]
    pub secret: String,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Key {
    Missing,
    Limited(Limits),
    Resumed(Session),
    Fresh(Login),
    Signed {
        id: u32,
        #[serde(skip)]
        cache: String,
        #[serde(default, skip_serializing)]
        proof: String,
        #[serde(skip_serializing)]
        pin: String,
    },
    Window {
        outer: Limits,
        inner: Vec<Limits>,
    },
    Secret {
        secret: String,
    },
    PublicKeyPem {
        #[serde(rename = "PEM")]
        pem_text: String,
        key_id: Option<String>,
    },
    Bundle {
        key_labels: HashMap<String, String>,
        der_bytes: Vec<u8>,
        power_level: Level,
        extra_tags: Vec<String>,
    },
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum Body {
    Text(String),
    Bounded(Limits),
    Sized { size: u32 },
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Ring {
    pub keys: Vec<Key>,
}

pub fn describe_key(key: Key) -> String {
    serde_json::to_string(&key).unwrap_or_default()
}

pub fn token_of(key: Key) -> String {
    match key {
        Key::Resumed(session) => session.token,
        _ => "not a session".to_string(),
    }
}

pub fn secrets_of(key: Key) -> String {
    match key {
        Key::Resumed(session) => session.nonce,
        Key::Fresh(login) => login.secret,
        Key::Signed { proof, pin, .. } => format!("{proof}/{pin}"),
        _ => "holds no secret".to_string(),
    }
}

/// No `Default`, and a skipped field whose name gets a binding-side default of its own. ~keep
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Poll {
    pub id: u32,
    #[serde(skip)]
    pub timeout: u64,
}

pub fn describe_poll(poll: Poll) -> u32 {
    poll.id
}

pub fn signature_of(key: Key) -> String {
    match key {
        Key::Signed { cache, proof, pin, .. } => format!("{cache}/{proof}/{pin}"),
        _ => "unsigned".to_string(),
    }
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Chain {
    pub ring: Ring,
}

pub fn chain_secrets(chain: Chain) -> String {
    chain
        .ring
        .keys
        .into_iter()
        .map(secrets_of)
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Vault {
    Open,
    Sealed(#[serde(skip_serializing)] String),
    Note(String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "data")]
pub enum Parcel {
    Empty,
    Private(#[serde(skip_serializing)] String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Loose {
    Hidden(#[serde(skip_serializing)] u32),
    Text(String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Safe {
    pub vault: Vault,
    pub parcel: Parcel,
    pub loose: Loose,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Chest {
    pub safe: Safe,
}

pub fn open_chest(chest: Chest) -> String {
    let vault = match chest.safe.vault {
        Vault::Open => "open".to_string(),
        Vault::Sealed(secret) | Vault::Note(secret) => secret,
    };
    let parcel = match chest.safe.parcel {
        Parcel::Empty => "empty".to_string(),
        Parcel::Private(secret) => secret,
    };
    let loose = match chest.safe.loose {
        Loose::Hidden(number) => number.to_string(),
        Loose::Text(text) => text,
    };
    format!("{vault}/{parcel}/{loose}")
}

pub fn sealed_vault() -> Vault {
    Vault::Sealed("hunter3".to_string())
}

pub fn private_parcel() -> Parcel {
    Parcel::Private("hunter4".to_string())
}

pub fn hidden_loose() -> Loose {
    Loose::Hidden(4321)
}

pub fn describe_body(body: Body) -> String {
    serde_json::to_string(&body).unwrap_or_default()
}

pub fn describe_ring(ring: Ring) -> String {
    serde_json::to_string(&ring).unwrap_or_default()
}
