//! Compile the binding crate each backend generates for functions and methods taking `&[&String]`,
//! `&[&char]`, `&Vec<Struct>` and their `Option` and `&Vec` forms, and the PHP binding of unit enum returns.

use alef::backends::extendr::ExtendrBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/borrow_shapes/core.rs");
const UNIT_ENUMS: &str = include_str!("fixtures/borrow_shapes/unit_enums.rs");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn generate(root: &Path, language: Language, backend: &dyn Backend, core: &str) -> PathBuf {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, core);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ruby\", \"php\", \"wasm\", \"r\", \"elixir\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    for (name, path) in [
        ("ruby", "packages/ruby/ext/sample_core_rb/src"),
        ("r", "packages/r/src/rust/src"),
        ("elixir", "packages/elixir/native/sample_core_nif/src"),
    ] {
        config.output_paths.insert(name.into(), root.join(path));
    }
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
    assert_eq!(manifests.len(), 1, "{language:?}: {manifests:?}");
    manifests.remove(0)
}

fn compile(language: Language, backend: &dyn Backend, core: &str, target: Option<&str>) {
    let temporary = tempfile::tempdir().expect("tempdir");
    let root = temporary.path();
    let manifest = generate(root, language, backend, core);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let output = std::env::var_os("ALEF_BORROW_SHAPES_TARGET_DIR")
        .map_or_else(|| root.join("target"), PathBuf::from)
        .join(format!("{language:?}"));
    let mut cargo = Command::new("cargo");
    cargo
        .args(["check", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", output)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "");
    if let Some(target) = target {
        cargo.args(["--target", target]);
    }
    let result = cargo.output().expect("spawns cargo");
    assert!(
        result.status.success(),
        "{language:?} binding does not compile:\n{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

macro_rules! compiles {
    ($($name:ident, $language:ident, $backend:ident, $target:expr;)*) => {$(
        #[test]
        #[ignore = "requires the language toolchain"]
        fn $name() {
            compile(Language::$language, &$backend, CORE, $target);
        }
    )*};
}

compiles! {
    python, Python, Pyo3Backend, None;
    node, Node, NapiBackend, None;
    ruby, Ruby, MagnusBackend, None;
    php, Php, PhpBackend, None;
    wasm, Wasm, WasmBackend, Some("wasm32-unknown-unknown");
    r, R, ExtendrBackend, None;
    elixir, Elixir, RustlerBackend, None;
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_unit_enum_returns() {
    compile(Language::Php, &PhpBackend, UNIT_ENUMS, None);
}

#[test]
fn php_returns_a_serde_unit_enum_without_requiring_debug() {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, UNIT_ENUMS);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    assert!(binding.contains("serde_json::to_value"), "{binding}");
    assert!(!binding.contains("{:?}"), "{binding}");
}

/// Assert that the PHP binding of `core` formats the return of `sample_core::{function}()` with `Debug`.
fn assert_php_formats_with_debug(core: &str, function: &str) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, core);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    let expected = format!("format!(\"{{:?}}\", sample_core::{function}())");
    assert!(binding.contains(&expected), "{binding}");
}

#[test]
fn php_formats_every_other_enum_return_with_debug() {
    const OTHERS: &str = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Data { Empty, Sized(u32) }

#[derive(Debug, Clone)]
pub enum Bare { First }

pub fn data() -> Data { Data::Empty }

pub fn bare() -> Bare { Bare::First }
";
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Php, &PhpBackend, OTHERS);
    let binding = std::fs::read_to_string(manifest.with_file_name("src").join("lib.rs")).expect("binding source");
    assert!(binding.contains("format!(\"{:?}\", sample_core::bare())"), "{binding}");
    assert!(
        binding.contains("serde_json::to_string(&sample_core::data())"),
        "{binding}"
    );
}

#[test]
#[ignore = "requires PHP with development headers"]
fn php_serde_data_enum_returns_need_no_debug() {
    const DATA: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Data { Empty, Sized(u32) }

pub fn data() -> Data { Data::Empty }

pub fn optional_data() -> Option<Data> { None }

pub fn all_data() -> Vec<Data> { Vec::new() }

pub struct Source;

impl Source {
    pub fn open() -> Source { Source }

    pub fn current(&self) -> Data { Data::Empty }
}
";
    compile(Language::Php, &PhpBackend, DATA, None);
}

#[test]
fn php_formats_an_enum_with_a_hidden_data_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[doc(hidden)] Sized(u32) }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}

#[test]
fn php_formats_an_enum_with_a_skipped_data_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[cfg_attr(alef, alef(skip))] Sized(u32) }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}

#[test]
fn php_formats_an_enum_with_an_untagged_variant_with_debug() {
    let core = "
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Kind { Plain, #[serde(untagged)] Other }

pub fn kind() -> Kind { Kind::Plain }
";
    assert_php_formats_with_debug(core, "kind");
}
