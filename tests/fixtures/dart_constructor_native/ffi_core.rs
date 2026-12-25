use std::time::Duration;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Blobs {
    pub limit: u64,
    pub name: String,
}

impl Default for Blobs {
    fn default() -> Self {
        Self {
            limit: 10,
            name: "b".to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub blobs: Blobs,
}

/// Every field has a Dart constant.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Plain {
    pub retries: u32,
    pub timeout: Duration,
}

impl Default for Plain {
    fn default() -> Self {
        Self {
            retries: 3,
            timeout: Duration::from_millis(250),
        }
    }
}
