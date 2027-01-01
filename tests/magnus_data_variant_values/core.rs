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

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Key {
    Missing,
    Limited(Limits),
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

pub fn describe_body(body: Body) -> String {
    serde_json::to_string(&body).unwrap_or_default()
}

pub fn describe_ring(ring: Ring) -> String {
    serde_json::to_string(&ring).unwrap_or_default()
}
