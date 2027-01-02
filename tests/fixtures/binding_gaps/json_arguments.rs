#[derive(Debug)]
pub struct ParseError;

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("parse")
    }
}

impl std::error::Error for ParseError {}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub fn tag(&self, value: serde_json::Value) -> String {
        format!("{}{value}", self.label)
    }

    pub fn named(value: &serde_json::Value) -> Shelf {
        Shelf {
            label: value.to_string(),
        }
    }

    pub async fn later(&self, value: Option<serde_json::Value>) -> bool {
        value.is_some()
    }
}

pub struct Vault;

impl Vault {
    pub fn open(seed: serde_json::Value) -> Vault {
        let _ = seed;
        Vault
    }

    pub fn keep(&self, value: serde_json::Value) -> String {
        value.to_string()
    }

    pub async fn fetch(&self, value: serde_json::Value) -> String {
        value.to_string()
    }
}

pub fn json_len(value: serde_json::Value) -> u64 {
    value.to_string().len() as u64
}

pub fn json_ref(value: &serde_json::Value) -> String {
    value.to_string()
}

pub fn maybe_json(value: Option<serde_json::Value>) -> bool {
    value.is_some()
}

pub fn try_json(value: serde_json::Value, shelf: Shelf) -> Result<String, ParseError> {
    Ok(format!("{}{value}", shelf.label))
}

pub fn json_and_shelf(shelf: Shelf, value: serde_json::Value) -> String {
    format!("{}{value}", shelf.label)
}

pub async fn json_later(value: serde_json::Value) -> String {
    value.to_string()
}
