use std::marker::PhantomData;

/// A constructor taking its own values: the binding can rebuild it.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Doc<'a> {
    pub size: u32,
    marker: PhantomData<&'a str>,
}

impl<'a> Doc<'a> {
    pub fn sized(size: u32) -> Doc<'a> {
        Doc {
            size,
            marker: PhantomData,
        }
    }
}

pub fn lent(doc: &Doc<'_>) -> u32 {
    doc.size
}

pub fn lent_all(docs: &[Doc<'_>]) -> u32 {
    docs.len() as u32
}
