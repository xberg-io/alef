#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub enum Algorithm {
    #[default]
    #[serde(rename = "HS256")]
    Hs256,
    #[serde(rename = "RS256")]
    Rs256,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub enum Framing {
    #[default]
    #[serde(rename = "text/plain")]
    Plain,
    #[serde(rename = "application/octet-stream")]
    Binary,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    #[default]
    ContentOnly,
    FullPage,
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    #[default]
    KeyValue,
    Array,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub algorithm: Algorithm,
    pub framing: Framing,
    pub mode: Mode,
    pub shape: Shape,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            algorithm: Algorithm::Hs256,
            framing: Framing::Plain,
            mode: Mode::ContentOnly,
            shape: Shape::KeyValue,
        }
    }
}

pub fn describe(options: Options) -> String {
    serde_json::to_string(&options).unwrap_or_default()
}
