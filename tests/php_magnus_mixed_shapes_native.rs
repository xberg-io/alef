//! DTO and trait-bridge shapes that must compile together in one PHP and one Ruby binding crate.

use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    Fast,
    Slow,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub struct Holder {
    pub shared: Arc<Mutex<Settings>>,
    pub spare: Option<Arc<Mutex<Settings>>>,
    pub label: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub names: HashMap<Mode, String>,
    pub extra: serde_json::Value,
    pub modes: HashMap<String, Mode>,
    pub fallback: Option<HashMap<Mode, Settings>>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    Raw { value: serde_json::Value },
    Named { name: String },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Loose {
    Text(String),
    Number(i64),
}

pub fn holder() -> Holder {
    Holder::default()
}

pub fn table(table: Table) -> Table {
    table
}

pub fn event(event: Event) -> Event {
    event
}

pub fn loose() -> Loose {
    Loose::Number(1)
}

pub fn raw() -> serde_json::Value {
    serde_json::Value::Null
}

pub trait Processor: Send + Sync {
    fn process(&self, input: String) -> String;
}

#[derive(Default)]
pub struct Registry {
    processors: Vec<Arc<dyn Processor>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, processor: Arc<dyn Processor>) {
        self.processors.push(processor);
    }
}

pub trait Visitor: Send {
    fn visit(&mut self, text: String) -> String;
}

pub type VisitorHandle = Arc<Mutex<dyn Visitor>>;

#[derive(Clone, Default)]
pub struct RenderOptions {
    pub width: u32,
    pub visitor: Option<VisitorHandle>,
}

pub fn render(options: RenderOptions) -> String {
    options.width.to_string()
}
"#;

const BRIDGES: &str = r#"
[[crates.trait_bridges]]
trait_name = "Processor"
exclude_languages = ["php:callbacks"]

[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "RenderOptions"
exclude_languages = ["php"]
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn check_binding(language: Language, name: &str, backend: &dyn Backend) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"{name}\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n{BRIDGES}"
    ))
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[language]).expect("scaffolds");
    let bindings = backend.generate_bindings(&api, &config).expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let target =
        std::env::var_os("ALEF_MIXED_SHAPES_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
    let result = Command::new("cargo")
        .args(["check", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", target.join(name))
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(
        result.status.success(),
        "{name} binding does not compile:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
#[ignore = "requires Cargo ext-php-rs dependencies and PHP development headers"]
fn should_compile_the_php_binding_of_mixed_shapes() {
    check_binding(Language::Php, "php", &alef::backends::php::PhpBackend);
}

#[test]
#[ignore = "requires Cargo magnus dependencies and Ruby headers"]
fn should_compile_the_ruby_binding_of_mixed_shapes() {
    check_binding(Language::Ruby, "ruby", &alef::backends::magnus::MagnusBackend);
}
