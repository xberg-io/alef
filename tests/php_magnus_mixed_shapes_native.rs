//! DTO and trait-bridge shapes that must compile together in one PHP and one Ruby binding crate.

use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"use std::collections::HashMap;
use std::path::PathBuf;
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
    pub count: Arc<Mutex<u64>>,
    pub maybe_count: Option<Arc<Mutex<u64>>>,
    pub location: Arc<Mutex<PathBuf>>,
    pub maybe_location: Option<Arc<Mutex<PathBuf>>>,
    pub tags: Arc<Mutex<Vec<String>>>,
    pub entries: Arc<Mutex<Vec<Settings>>>,
    pub maybe_entries: Option<Arc<Mutex<Vec<Settings>>>>,
    pub weights: Arc<Mutex<HashMap<String, u64>>>,
    pub maybe_weights: Option<Arc<Mutex<HashMap<String, u64>>>>,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub names: HashMap<Mode, String>,
    pub extra: serde_json::Value,
    pub modes: HashMap<String, Mode>,
    pub fallback: Option<HashMap<Mode, Settings>>,
    pub groups: HashMap<Mode, Vec<Settings>>,
    pub sizes: HashMap<Mode, u64>,
    // PHP_ONLY
    pub by_mode: Option<HashMap<Mode, Vec<u64>>>,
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

/// The fixture sources in `root`, extracted and configured for `language`.
fn fixture(root: &Path, language: Language, name: &str, extra: &str) -> (ApiSurface, ResolvedCrateConfig) {
    let source = root.join("crates/sample/src/lib.rs");
    // Ruby does not yet convert a map of paths or JSON values keyed by an enum. ~keep
    let paths = match language {
        Language::Php => "pub paths: HashMap<Mode, PathBuf>, pub payloads: HashMap<Mode, serde_json::Value>,",
        _ => "",
    };
    write(&source, &format!("{}{extra}", CORE.replace("// PHP_ONLY", paths)));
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
    (api, config)
}

fn check_binding(language: Language, name: &str, backend: &dyn Backend) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let (api, config) = fixture(root, language, name, "");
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

#[test]
fn should_reject_an_options_bridge_taking_mutable_options_for_ruby() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (api, config) = fixture(
        dir.path(),
        Language::Ruby,
        "ruby",
        "pub fn render_in_place(options: &mut RenderOptions) { options.width += 1; }\n",
    );
    let error = alef::backends::magnus::MagnusBackend
        .generate_bindings(&api, &config)
        .expect_err("Ruby cannot write the options back");
    assert!(
        error.to_string().starts_with(
            "`render_in_place` takes a `&mut` parameter (`options`) that the Ruby binding cannot write back."
        ),
        "{error}"
    );
}
