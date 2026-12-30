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
    extract(directory, CORE)
}

fn extract(directory: &Path, core: &str) -> ApiSurface {
    let source = directory.join("core.rs");
    std::fs::write(&source, core).unwrap();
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
    render_dart(&surface(directory.path()), extra).unwrap()
}

fn render_dart(api: &ApiSurface, extra: &str) -> anyhow::Result<String> {
    Ok(DartBackend
        .generate_bindings(api, &config("dart", extra))?
        .into_iter()
        .map(|file| file.content)
        .collect::<Vec<_>>()
        .join("\n"))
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
    // Only the parameters are nullable; the properties keep their real types.
    for declaration in [
        "public int $retries;",
        "public string $name;",
        "public ?string $nickname;",
    ] {
        assert!(stubs.contains(declaration), "missing `{declaration}`:\n{stubs}");
    }
    assert!(!stubs.contains("public readonly ?int $retries"), "{stubs}");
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
        // `limit` has no constant, so `Settings` is written out with the other defaults on it.
        "this.retries = 3,",
        "this.name = \"x\",",
        "this.mode = Mode.fast,",
        "this.inner = const Inner(),",
        "this.weights = const [],",
        "BigInt? limit,",
        "}) : limit = limit ?? BigInt.from(10);",
        // `Inner` has one field, and `const Inner()` needs it defaulted.
        "@Default(\"\") String label",
    ] {
        assert!(source.contains(expected), "missing `{expected}`:\n{source}");
    }
    assert!(!source.contains("required String label"), "{source}");
}

#[test]
fn should_require_a_field_less_struct_in_the_ffi_style() {
    let directory = tempfile::tempdir().unwrap();
    let api = extract(
        directory.path(),
        r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Marker {}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Holder { pub marker: Marker, pub count: u32 }
"#,
    );

    let source = render_dart(&api, "style = \"ffi\"\nconstructor_defaults = true").unwrap();

    assert!(source.contains("required Marker marker"), "{source}");
    assert!(!source.contains("const Marker()"), "{source}");
}

/// An extension field of type `ty` whose Rust default is the type's zero.
fn extension(ty: &str, style: &str) -> anyhow::Result<String> {
    let directory = tempfile::tempdir().unwrap();
    let api = extract(
        directory.path(),
        &format!(
            "#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]\n\
             #[alef(legacy_constructor_fields = [\"url\"])]\n\
             pub struct Response {{ pub url: String, pub added: {ty} }}\n"
        ),
    );
    render_dart(&api, &format!("style = \"{style}\""))
}

#[test]
fn should_reject_an_extension_default_dart_has_no_constant_for() {
    for (ty, style) in [
        ("Vec<u32>", "frb"),
        ("Vec<f64>", "frb"),
        ("Vec<std::time::Duration>", "frb"),
        ("Vec<u8>", "frb"),
        ("Vec<u8>", "ffi"),
    ] {
        let error = extension(ty, style).expect_err(ty).to_string();
        assert!(error.contains("Response.added"), "{ty} {style}: {error}");
    }
    for (ty, style) in [("Vec<String>", "frb"), ("Vec<bool>", "frb"), ("Vec<u32>", "ffi")] {
        assert!(extension(ty, style).is_ok(), "{ty} {style}");
    }
    // A `BigInt` has no constant, so the `dart:ffi` class falls back in its constructor instead.
    for ty in ["u64", "usize"] {
        let source = extension(ty, "ffi").expect(ty);
        assert!(source.contains("added = added ?? BigInt.zero"), "{ty}: {source}");
    }
}

#[test]
fn should_fall_back_to_big_int_zero_for_a_wide_integer_extension_default() {
    for ty in ["u64", "usize"] {
        let source = extension(ty, "frb").expect(ty);

        // The bridge crate marks the fallback; the constructor rewrite after FRB codegen applies it. ~keep
        let marker = r#"alef-field-fallback: ["Response","added","BigInt.zero"]"#;
        assert!(source.contains(marker), "{ty}: {source}");
    }
}

#[test]
fn should_render_an_explicit_none_extension_default_as_null() {
    for (ty, style) in [
        ("Option<Vec<u8>>", "frb"),
        ("Option<Vec<u32>>", "frb"),
        ("Option<std::time::Duration>", "ffi"),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let api = extract(
            directory.path(),
            &format!(
                "#[derive(Clone, serde::Serialize, serde::Deserialize)]\n\
                 #[alef(legacy_constructor_fields = [\"url\"])]\n\
                 pub struct Response {{ pub url: String, pub added: {ty} }}\n\
                 impl Default for Response {{\n\
                     fn default() -> Self {{ Self {{ url: String::new(), added: None }} }}\n\
                 }}\n"
            ),
        );
        let rendered = render_dart(&api, &format!("style = \"{style}\""));
        assert!(rendered.is_ok(), "{ty} {style}: {:?}", rendered.err());
    }
}

#[test]
fn should_construct_frb_classes_with_the_rust_defaults_when_opted_in() {
    let mirror = dart("constructor_defaults = true");
    // The shape flutter_rust_bridge generates. It has no `Unreached` class: the bridge never
    // reaches that type.
    let generated = r#"
import 'dart:typed_data';
class PlatformInt64Util {
  static int from(int value) => value;
}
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
  final settings = Settings();
  if (settings.limit != BigInt.from(10) || settings.weights.isNotEmpty) {
    throw StateError('values without a constant');
  }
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
    assert!(rewritten.contains("limit = limit ?? BigInt.from(10)"), "{rewritten}");
    assert!(rewritten.contains("weights = weights ?? Int64List(0)"), "{rewritten}");
    let again = alef::backends::dart::apply_constructor_defaults(&rewritten, &mirror).unwrap();
    assert_eq!(again, rewritten);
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
