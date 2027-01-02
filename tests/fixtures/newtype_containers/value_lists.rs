#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Schema(pub serde_json::Value);

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub schemas: Vec<Schema>,
    pub maybe_schemas: Option<Vec<Schema>>,
    pub plain: Option<Vec<serde_json::Value>>,
}

pub fn keep(value: Holder) -> Holder {
    value
}
