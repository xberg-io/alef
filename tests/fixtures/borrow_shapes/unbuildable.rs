/// No constructor at all.
#[derive(Clone)]
pub struct Bare<'a> {
    pub title: Cow<'a, str>,
}

pub fn bare(doc: &Bare<'_>) -> u32 {
    doc.title.len() as u32
}

pub fn bare_all(docs: &[Bare<'_>]) -> u32 {
    docs.len() as u32
}
