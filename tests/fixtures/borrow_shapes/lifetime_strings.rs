use std::borrow::Cow;

/// A constructor taking the string the binding holds, so the binding can rebuild it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Doc<'a> {
    pub title: Cow<'a, str>,
}

impl<'a> Doc<'a> {
    pub fn titled(title: Cow<'a, str>) -> Doc<'a> {
        Doc { title }
    }
}

pub fn lent(doc: &Doc<'_>) -> u32 {
    doc.title.len() as u32
}

pub fn lent_all(docs: &[Doc<'_>]) -> u32 {
    docs.len() as u32
}
