/// A label.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Label(pub String);

fn joined(labels: &[Label]) -> String {
    labels
        .iter()
        .map(|label| label.0.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

/// Joins borrowed labels.
pub fn join(labels: &[Label]) -> String {
    joined(labels)
}

/// Joins borrowed labels, later.
pub async fn join_later(labels: &[Label]) -> String {
    joined(labels)
}

/// Joins optional borrowed labels.
pub fn join_maybe(labels: Option<&[Label]>) -> String {
    labels.map(joined).unwrap_or_default()
}

/// Joins a borrowed list.
pub fn join_list(labels: &Vec<Label>) -> String {
    joined(labels)
}

/// Joins owned labels.
pub fn join_owned(labels: Vec<Label>) -> String {
    joined(&labels)
}

/// Client.
#[derive(Debug, Clone, Default)]
pub struct Client {}

impl Client {
    /// New.
    pub fn new() -> Self {
        Self {}
    }

    /// Joins borrowed labels.
    pub fn join(&self, labels: &[Label]) -> String {
        joined(labels)
    }

    /// Joins optional borrowed labels.
    pub fn join_maybe(&self, labels: Option<&[Label]>) -> String {
        labels.map(joined).unwrap_or_default()
    }

    /// Joins owned labels.
    pub fn join_owned(&self, labels: Vec<Label>) -> String {
        joined(&labels)
    }

    /// Takes one label.
    pub fn one(&self, label: Label) -> String {
        label.0
    }

    /// Takes a label that may be absent.
    pub fn maybe_one(&self, label: Option<Label>) -> String {
        label.map(|label| label.0).unwrap_or_default()
    }

    /// Returns labels.
    pub fn labels(&self) -> Vec<Label> {
        Vec::new()
    }

    /// Returns one label.
    pub fn first(&self) -> Option<Label> {
        None
    }

    /// Joins borrowed labels, later.
    pub async fn join_later(&self, labels: &[Label]) -> String {
        joined(labels)
    }

    /// Counts borrowed labels without a client.
    pub fn count(labels: &[Label]) -> u32 {
        labels.len() as u32
    }
}
