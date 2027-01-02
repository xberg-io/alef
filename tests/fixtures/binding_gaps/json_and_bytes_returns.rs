#[derive(Debug)]
pub struct ReadError;

impl std::fmt::Display for ReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("read")
    }
}

impl std::error::Error for ReadError {}

pub fn make_json() -> serde_json::Value {
    serde_json::Value::Null
}

pub fn maybe_made() -> Option<serde_json::Value> {
    None
}

pub fn made_list() -> Vec<serde_json::Value> {
    Vec::new()
}

pub fn try_json() -> Result<serde_json::Value, ReadError> {
    Ok(serde_json::Value::Null)
}

pub fn make_bytes() -> Vec<u8> {
    Vec::new()
}

pub fn maybe_bytes() -> Option<Vec<u8>> {
    None
}

pub fn try_bytes() -> Result<Vec<u8>, ReadError> {
    Ok(Vec::new())
}

pub async fn json_soon(text: String) -> serde_json::Value {
    serde_json::Value::String(text)
}

pub async fn bytes_soon() -> Result<Vec<u8>, ReadError> {
    Ok(Vec::new())
}
