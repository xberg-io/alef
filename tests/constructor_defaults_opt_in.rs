//! alef#1241: `[crates.php]` and `[crates.dart] constructor_defaults` make every constructor
//! argument with a Rust default optional.

use alef::backends::dart::DartBackend;
use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Mode { Slow, #[default] Fast }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Inner { pub label: String }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Unreached { pub flag: bool }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub retries: u32,
    pub name: String,
    pub mode: Mode,
    pub inner: Inner,
    pub limit: u64,
    pub weights: Vec<u32>,
    pub tags: Vec<String>,
    pub nickname: Option<String>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            retries: 3,
            name: "x".to_string(),
            mode: Mode::Fast,
            inner: Inner::default(),
            limit: 10,
            weights: Vec::new(),
            tags: Vec::new(),
            nickname: None,
        }
    }
}
pub fn run(settings: Settings) -> u32 { settings.retries }
"#;

fn surface(directory: &Path) -> ApiSurface {
    let source = directory.join("core.rs");
    std::fs::write(&source, CORE).unwrap();
    alef::extract::extractor::extract(&[source.as_path()], "fixture", "1.0.0", None).unwrap()
}

fn config(language: &str, extra: &str) -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=[\"{language}\"]\n[[crates]]\nname=\"fixture\"\nsources=[\"core.rs\"]\n\
         [crates.{language}]\n{extra}\n"
    ))
    .unwrap();
    raw.resolve().unwrap().remove(0)
}

/// The PHP extension source and its PHPStan stub.
fn php(extra: &str) -> (String, String) {
    let directory = tempfile::tempdir().unwrap();
    let api = surface(directory.path());
    let mut config = config("php", extra);
    std::fs::create_dir_all(directory.path().join("binding/src")).unwrap();
    std::fs::write(
        directory.path().join("binding/Cargo.toml"),
        "[dependencies]\nserde=\"1\"\nserde_json=\"1\"\n",
    )
    .unwrap();
    config
        .output_paths
        .insert("php".into(), directory.path().join("binding/src"));
    let source = PhpBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.file_name().is_some_and(|name| name == "lib.rs"))
        .unwrap()
        .content;
    let stubs = PhpBackend.generate_type_stubs(&api, &config).unwrap();
    (source, stubs.into_iter().map(|file| file.content).collect())
}

fn dart(extra: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    DartBackend
        .generate_bindings(&surface(directory.path()), &config("dart", extra))
        .unwrap()
        .into_iter()
        .map(|file| file.content)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn should_start_the_php_constructor_from_the_rust_default_when_opted_in() {
    let (source, stubs) = php("constructor_defaults = true");

    for expected in [
        "let mut __alef_core_defaults = <Self as ::core::default::Default>::default();",
        "if let Some(value) = retries { __alef_core_defaults.retries = value; }",
        "if let Some(value) = inner.cloned() { __alef_core_defaults.inner = value; }",
        "if let Some(value) = nickname { __alef_core_defaults.nickname = Some(value); }",
    ] {
        assert!(source.contains(expected), "missing `{expected}`:\n{source}");
    }
    for name in [
        "retries", "name", "mode", "inner", "limit", "weights", "tags", "nickname",
    ] {
        assert!(stubs.contains(&format!("${name} = null")), "{name}:\n{stubs}");
    }
}

#[test]
fn should_keep_the_php_constructor_without_the_option() {
    let (source, stubs) = php("");

    assert!(!source.contains("if let Some(value) = retries"), "{source}");
    assert!(!stubs.contains("$retries = null"), "{stubs}");
}

#[test]
fn should_default_dart_ffi_factory_arguments_that_have_a_constant() {
    let source = dart("style = \"ffi\"\nconstructor_defaults = true");

    for expected in [
        "@Default(3) int retries",
        "@Default(\"x\") String name",
        "@Default(Mode.fast) Mode mode",
        "@Default(const Inner()) Inner inner",
        "@Default(const []) List<int> weights",
        "required BigInt limit",
    ] {
        assert!(source.contains(expected), "missing `{expected}`:\n{source}");
    }
}

#[test]
fn should_construct_frb_classes_with_the_rust_defaults_when_opted_in() {
    let mirror = dart("constructor_defaults = true");
    // The shape flutter_rust_bridge generates. It has no `Unreached` class: the bridge never
    // reaches that type.
    let generated = r#"
import 'dart:typed_data';
enum Mode { slow, fast }
class Inner {
  final String label;
  const Inner({required this.label});
}
class Settings {
  final int retries;
  final String name;
  final Mode mode;
  final Inner inner;
  final BigInt limit;
  final Int64List weights;
  final List<String> tags;
  final String? nickname;
  const Settings({
    required this.retries,
    required this.name,
    required this.mode,
    required this.inner,
    required this.limit,
    required this.weights,
    required this.tags,
    this.nickname,
  });
}
void main() {
  final settings = Settings(limit: BigInt.from(10), weights: Int64List(0));
  if (settings.retries != 3 || settings.name != 'x' || settings.mode != Mode.fast) {
    throw StateError('scalar defaults');
  }
  if (settings.inner.label != '' || settings.tags.isNotEmpty || settings.nickname != null) {
    throw StateError('nested and collection defaults');
  }
}
"#;

    let rewritten = alef::backends::dart::apply_constructor_defaults(generated, &mirror).unwrap();

    assert!(rewritten.contains("this.inner = const Inner(),"), "{rewritten}");
    assert!(rewritten.contains("required this.limit,"), "{rewritten}");
    assert!(rewritten.contains("required this.weights,"), "{rewritten}");
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("probe.dart");
    std::fs::write(&path, rewritten).unwrap();
    let output = Command::new("dart").arg(&path).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn should_record_no_dart_field_defaults_without_the_option() {
    let mirror = dart("");

    assert!(!mirror.contains("alef-field-default"), "{mirror}");
}
