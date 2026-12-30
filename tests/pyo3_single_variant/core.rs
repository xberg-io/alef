#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Location {
    pub line: u32,
}

#[derive(Clone)]
pub enum Source {
    Path(String),
}

#[derive(Clone)]
pub enum Named {
    At(Location),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Tagged {
    At(Location),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Untagged {
    Text(String),
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum UntaggedPair {
    Pair(u32, u32),
}

#[derive(Clone)]
pub enum Fields {
    Span { start: u32 },
}

#[derive(Clone)]
#[non_exhaustive]
pub enum Open {
    At(Location),
}

pub fn source() -> Source {
    Source::Path("a".to_string())
}

pub fn named() -> Named {
    Named::At(Location { line: 1 })
}

pub fn tagged() -> Tagged {
    Tagged::At(Location { line: 2 })
}

pub fn untagged() -> Untagged {
    Untagged::Text("b".to_string())
}

pub fn untagged_pair() -> UntaggedPair {
    UntaggedPair::Pair(3, 4)
}

pub fn fields() -> Fields {
    Fields::Span { start: 5 }
}

pub fn open() -> Open {
    Open::At(Location { line: 6 })
}

#[derive(Clone)]
pub enum Gated {
    At(Location),
    #[cfg(feature = "extra")]
    Extra(Location),
}

pub fn gated() -> Gated {
    Gated::At(Location { line: 7 })
}
