/// No constructor at all.
#[derive(Clone)]
pub struct Bare<'a> {
    pub title: Cow<'a, str>,
}

/// A constructor that borrows what the binding holds by value.
#[derive(Clone)]
pub struct View<'a> {
    pub title: &'a str,
}

impl<'a> View<'a> {
    pub fn titled(title: &'a str) -> View<'a> {
        View { title }
    }
}

pub fn bare(doc: &Bare<'_>) -> u32 {
    doc.title.len() as u32
}

pub fn bare_all(docs: &[Bare<'_>]) -> u32 {
    docs.len() as u32
}

pub fn viewed(doc: &View<'_>) -> u32 {
    doc.title.len() as u32
}
