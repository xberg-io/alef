use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A unit enum used as a map key.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Fast,
    Careful,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub tags: HashMap<Mode, String>,
}

pub fn keep(settings: Settings) -> Settings {
    settings
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum VisitResult {
    #[default]
    Continue,
    Skip,
    Custom(String),
}

#[derive(Debug, Clone)]
pub struct NodeContext {
    pub tag: String,
    pub depth: u32,
}

pub trait Visitor: std::fmt::Debug {
    fn visit_text(&mut self, ctx: &NodeContext, text: &str) -> VisitResult {
        let _ = (ctx, text);
        VisitResult::Continue
    }
}

pub type VisitorHandle = Arc<Mutex<dyn Visitor + Send>>;

/// Holds a visitor, so it has no serde implementations.
#[derive(Default, Clone)]
pub struct RenderOptions {
    pub visitor: Option<VisitorHandle>,
    pub width: u32,
}

/// Cannot fail.
pub fn render(input: String, options: Option<RenderOptions>) -> String {
    let _ = options;
    input
}
