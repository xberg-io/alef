use std::collections::HashMap;

#[derive(Clone, Default)]
pub struct Metadata {
    pub authors: Option<Vec<String>>,
    pub extra: Option<HashMap<String, String>>,
}
