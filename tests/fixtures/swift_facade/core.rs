use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Fast,
    Thorough,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Circle { radius: u32 },
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bag {
    pub label: String,
    pub meta: serde_json::Value,
    pub shapes: HashMap<String, Shape>,
    pub groups: Vec<Vec<String>>,
    pub mode: Mode,
}

/// Its constructor takes the map and the value as JSON text.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Options {
    pub weights: HashMap<String, u32>,
    pub extra: serde_json::Value,
    pub initial: char,
}

pub fn tag(labels: HashMap<String, String>) -> u32 {
    labels.len() as u32
}

pub fn counts(values: HashMap<String, u32>) -> u32 {
    values.len() as u32
}

pub fn maybe_tag(labels: Option<HashMap<String, String>>) -> u32 {
    labels.map_or(0, |l| l.len() as u32)
}

pub fn describe(name: String, mode: Mode, labels: HashMap<String, String>) -> u32 {
    let _ = (name, mode);
    labels.len() as u32
}

pub fn select(name: Option<String>, modes: Vec<Mode>, names: Vec<String>) -> u32 {
    let _ = (name, modes);
    names.len() as u32
}

pub async fn describe_later(name: String, shape: Shape, names: Vec<String>) -> u32 {
    let _ = (name, shape);
    names.len() as u32
}

pub fn fallible_shape() -> Result<Option<Shape>, String> {
    Ok(None)
}

pub fn maybe_shape() -> Option<Shape> {
    None
}

pub fn shapes() -> Vec<Shape> {
    Vec::new()
}

pub fn fallible_shapes() -> Result<Vec<Shape>, String> {
    Ok(Vec::new())
}

#[derive(Default)]
pub struct Session {
    token: String,
}

impl Session {
    pub fn new(token: String) -> Self {
        Self { token }
    }

    pub fn analyze(&self, input: String, mode: Mode) -> Result<String, String> {
        let _ = (input, mode);
        Err("unimplemented".to_string())
    }

    pub fn pick(&self, mode: Option<Mode>, modes: Vec<Mode>) -> u32 {
        let _ = mode;
        modes.len() as u32
    }

    pub fn draw(&self, shape: Shape, shapes: Vec<Shape>, maybe: Option<Shape>) -> u32 {
        let _ = (shape, maybe);
        shapes.len() as u32
    }

    pub fn label(&self, labels: HashMap<String, String>, names: Vec<String>) -> u32 {
        let _ = names;
        labels.len() as u32
    }

    pub fn names(&self, names: Vec<String>) -> u32 {
        names.len() as u32
    }

    pub fn greet(&self, name: String, title: Option<String>) -> String {
        let _ = title;
        name
    }

    pub fn relabel(&self, name: String, labels: Option<HashMap<String, String>>, note: Option<String>) -> u32 {
        let _ = (name, labels, note);
        0
    }

    pub async fn send(&self, name: String, mode: Mode) -> u32 {
        let _ = (name, mode);
        0
    }

    pub fn mix_json(&self, note: serde_json::Value, mode: Mode) -> u32 {
        let _ = (note, mode);
        0
    }

    pub fn mix_char(&self, mark: char, maybe: Option<char>, names: Vec<String>) -> u32 {
        let _ = (mark, maybe);
        names.len() as u32
    }

    pub fn paths(&self, paths: Vec<std::path::PathBuf>) -> u32 {
        paths.len() as u32
    }

    pub fn values(&self, values: Vec<serde_json::Value>) -> u32 {
        values.len() as u32
    }

    pub fn marks(&self, marks: Vec<char>, mode: Mode) -> u32 {
        let _ = mode;
        marks.len() as u32
    }

    pub fn single_path(&self, path: std::path::PathBuf) -> u32 {
        path.as_os_str().len() as u32
    }

    pub fn optional_paths(&self, path: Option<std::path::PathBuf>, many: Option<Vec<std::path::PathBuf>>) -> u32 {
        u32::from(path.is_some()) + many.map_or(0, |paths| paths.len() as u32)
    }

    pub fn lone_value(&self, value: serde_json::Value) -> u32 {
        u32::from(!value.is_null())
    }

    pub fn borrowed_value(&self, value: &serde_json::Value) -> u32 {
        u32::from(!value.is_null())
    }

    pub fn maybe_value(&self, value: Option<serde_json::Value>) -> u32 {
        u32::from(value.is_some())
    }

    pub fn maybe_borrowed_value(&self, value: Option<&serde_json::Value>) -> u32 {
        u32::from(value.is_some())
    }

    pub fn fill(&self, bag: Bag) -> u32 {
        bag.groups.len() as u32
    }

    pub fn mode(&self) -> Mode {
        Mode::Fast
    }

    pub fn last_mode(&self) -> Option<Mode> {
        None
    }

    pub fn shape(&self) -> Result<Option<Shape>, String> {
        Ok(None)
    }

    pub fn modes(&self) -> Vec<Mode> {
        Vec::new()
    }

    pub fn all_shapes(&self) -> Vec<Shape> {
        Vec::new()
    }

    pub async fn next_shape(&self) -> Option<Shape> {
        None
    }
}

pub fn free_mix(mark: char, maybe: Option<char>, marks: Vec<char>, paths: Vec<std::path::PathBuf>, mode: Mode) -> u32 {
    let _ = (mark, maybe, mode);
    (marks.len() + paths.len()) as u32
}

/// The recorded and the canonical signature both take JSON text, so both are throwing `new`s.
#[derive(Clone, Default, Serialize, Deserialize)]
#[cfg_attr(alef, alef(constructor_history = [["weights"]]))]
pub struct Versioned {
    pub weights: HashMap<String, u32>,
    pub initial: char,
}

/// A first-class DTO whose instance methods take a `char`.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Stamp {
    pub label: String,
}

impl Stamp {
    pub fn mark(&self, mark: char, maybe: Option<char>) -> String {
        let _ = maybe;
        format!("{}{mark}", self.label)
    }

    pub fn annotate(&self, value: serde_json::Value, maybe: Option<&serde_json::Value>) -> String {
        format!("{}{value}{maybe:?}", self.label)
    }
}

pub fn restamp(stamp: Stamp) -> Stamp {
    stamp
}

pub fn make_json() -> serde_json::Value {
    serde_json::Value::Null
}

pub fn maybe_made() -> Option<serde_json::Value> {
    None
}

pub fn made_list() -> Vec<serde_json::Value> {
    Vec::new()
}

pub fn try_made() -> Result<Option<serde_json::Value>, String> {
    Ok(None)
}

pub fn try_listed() -> Result<Vec<serde_json::Value>, String> {
    Ok(Vec::new())
}

pub async fn maybe_soon() -> Option<serde_json::Value> {
    None
}

pub async fn listed_soon() -> Vec<serde_json::Value> {
    Vec::new()
}

pub async fn maybe_bytes_soon() -> Option<Vec<u8>> {
    None
}

pub fn try_json() -> Result<serde_json::Value, String> {
    Ok(serde_json::Value::Null)
}

pub fn make_bytes() -> Vec<u8> {
    Vec::new()
}

pub fn maybe_bytes() -> Option<Vec<u8>> {
    None
}

pub fn try_bytes() -> Result<Vec<u8>, String> {
    Ok(Vec::new())
}

pub async fn json_soon() -> serde_json::Value {
    serde_json::Value::Null
}

pub async fn bytes_soon() -> Vec<u8> {
    Vec::new()
}
