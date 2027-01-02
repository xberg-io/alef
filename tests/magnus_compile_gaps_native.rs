//! Core shapes whose generated Ruby binding did not compile.

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const ENUM_KEYED_MAPS: &str = r#"
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
pub enum Kind { A, B }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub paths: HashMap<Kind, PathBuf>,
    pub values: HashMap<Kind, serde_json::Value>,
    pub maybe_paths: Option<HashMap<Kind, PathBuf>>,
    pub maybe_values: Option<HashMap<Kind, serde_json::Value>>,
    pub named_paths: HashMap<String, PathBuf>,
}

pub fn round_trip(holder: Holder) -> Holder { holder }
"#;

const OPAQUE_DEFAULT_ARGUMENT: &str = r#"
#[derive(Default)]
pub struct Handle { hits: std::sync::atomic::AtomicU64 }

impl Handle {
    pub fn hits(&self) -> u64 { self.hits.load(std::sync::atomic::Ordering::Relaxed) }
}

pub fn open_handle() -> Handle { Handle::default() }
pub fn inspect(handle: &Handle) -> bool { handle.hits() == 0 }
"#;

const BORROWED_RETURN_BESIDE_A_LOCKED_HANDLE: &str = r#"
pub struct Counter { hits: u64, name: String }

impl Counter {
    pub fn bump(&mut self) { self.hits += 1; }
    pub fn name_if_ahead(&self, other: &Counter) -> &str {
        if self.hits > other.hits { &self.name } else { "" }
    }
    pub fn name_if_behind<'a>(&'a self, other: &Counter) -> &'a str {
        if self.hits < other.hits { &self.name } else { "" }
    }
}

impl Counter {
    pub fn checked_name(&self, other: &Counter) -> Result<&str, std::fmt::Error> { Ok(self.name_if_ahead(other)) }
}

pub fn open_counter() -> Counter { Counter { hits: 0, name: "c".to_string() } }
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

/// `cargo check` the Ruby binding generated for the core crate `core`.
fn check_ruby_binding(core: &str) {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("crates/sample-core/src/lib.rs");
    write(&source, core);
    write(
        &root.path().join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.path().to_path_buf());
    config
        .output_paths
        .insert("ruby".into(), root.path().join("packages/ruby/ext/sample_core_rb/src"));
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Ruby]).expect("scaffolds");
    let bindings = MagnusBackend.generate_bindings(&api, &config).expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.path().join(&file.path);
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
        std::env::var_os("ALEF_MAGNUS_GAPS_TARGET_DIR").map_or_else(|| root.path().join("target"), PathBuf::from);
    let output = Command::new("cargo")
        .args(["check", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(
        output.status.success(),
        "the Ruby binding does not compile:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_enum_keyed_maps_of_paths_and_json_values() {
    check_ruby_binding(ENUM_KEYED_MAPS);
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_a_free_function_borrowing_an_opaque_default_type() {
    check_ruby_binding(OPAQUE_DEFAULT_ARGUMENT);
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_a_borrowed_return_from_a_method_locking_another_handle() {
    check_ruby_binding(BORROWED_RETURN_BESIDE_A_LOCKED_HANDLE);
}
