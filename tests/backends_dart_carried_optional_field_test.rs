//! Regression tests for Dart FRB generation with a carried skipped `Option<T>` field.
//!
//! flutter_rust_bridge rejects `Option<Option<T>>` without indirection. The Dart mirror must
//! encode a carried optional core field in a FRB-safe shape while preserving the three states
//! (not carried, carried `None`, carried `Some(value)`).

use std::path::Path;
use std::process::{Command, Output};

const CORE: &str = r#"
#[derive(Clone, Default)]
pub struct Options {
    pub name: String,
    #[cfg_attr(alef, alef(skip))]
    pub source_name: Option<String>,
}

pub fn echo(options: Options) -> Options {
    options
}

#[derive(Clone, Default)]
pub struct CacheControl {
    pub kind: String,
}

#[derive(Clone, Default)]
pub struct Tool {
    pub name: String,
    #[cfg_attr(alef, alef(skip))]
    pub cache_control: Option<CacheControl>,
    #[cfg_attr(alef, alef(skip))]
    pub dir: std::path::PathBuf,
}

pub fn apply(tool: Tool, cache_control: CacheControl) -> Tool {
    Tool { cache_control: Some(cache_control), ..tool }
}
"#;

const ALEF_CONFIG: &str = r#"
[workspace]
alef_version = "__ALEF_VERSION__"
languages = ["dart"]

[[crates]]
name = "sample"
core_import = "sample"
sources = ["src/lib.rs"]
version_from = "Cargo.toml"
"#;

fn fixture() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("src")).unwrap();
    std::fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(root.path().join("src/lib.rs"), CORE).unwrap();
    std::fs::write(
        root.path().join("alef.toml"),
        ALEF_CONFIG.replace("__ALEF_VERSION__", env!("CARGO_PKG_VERSION")),
    )
    .unwrap();
    root
}

fn output_text(output: &Output) -> String {
    format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

fn generate_rust_only(root: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .args(["generate", "--skip-frb", "--skip-compile", "--jobs", "1"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", output_text(&output));
    std::fs::read_to_string(root.join("packages/dart/rust/src/lib.rs")).unwrap()
}

#[test]
fn carried_optional_field_uses_frb_safe_storage_and_three_state_conversions() {
    let root = fixture();
    let lib = generate_rust_only(root.path());

    assert!(
        lib.contains("#[frb(name = \"alefCarriedSourceName\")]"),
        "the carried storage must use a public Dart identifier accessible from frb_generated.dart:\n{lib}"
    );
    assert!(
        lib.contains("__alef_carried_source_name: Option<Vec<String>>,"),
        "FRB cannot parse nested options; optional carries must use Option<Vec<T>>:\n{lib}"
    );
    assert!(
        !lib.contains("Option<Option<String>>"),
        "nested optional storage must not reach FRB:\n{lib}"
    );
    assert!(
        lib.contains("__alef_carried_source_name: Some(v.source_name.map(|s| s.into()).into_iter().collect())"),
        "core-to-mirror must encode unset/None/Some into the three states:\n{lib}"
    );
    assert!(
        lib.contains("if let Some(__alef_carried_value) = v.__alef_carried_source_name {")
            && lib.contains("let __alef_carried_value = __alef_carried_value.into_iter().next();")
            && lib.contains("__result.source_name = __alef_carried_value.map(Into::into);"),
        "mirror-to-core must distinguish unset from carried None:\n{lib}"
    );
}

/// flutter_rust_bridge resolves a type by name: a core path in a mirror struct comes out of
/// `frb_generated.rs` as the distinct mirror type, and the crate fails with E0308/E0599. ~keep
#[test]
fn carried_fields_are_stored_as_mirror_types() {
    let root = fixture();
    let lib = generate_rust_only(root.path());

    assert!(
        lib.contains("__alef_carried_cache_control: Option<Vec<CacheControl>>,"),
        "a carried named field must be stored as its mirror type:\n{lib}"
    );
    assert!(
        lib.contains("__alef_carried_dir: Option<String>,"),
        "frb_generated.rs does not import std paths, so a carried path is stored as a string:\n{lib}"
    );
}

fn frb_codegen_available() -> bool {
    let Ok(output) = Command::new("flutter_rust_bridge_codegen").arg("--version").output() else {
        return false;
    };
    output.status.success() && output_text(&output).contains("2.13.0")
}

#[test]
fn frb_codegen_accepts_the_carried_optional_skip_field() {
    if !frb_codegen_available() {
        return;
    }
    let root = fixture();
    generate_rust_only(root.path());

    let dart_root = root.path().join("packages/dart");
    std::fs::create_dir_all(dart_root.join("lib/src/sample_bridge_generated")).unwrap();
    std::fs::write(
        dart_root.join("pubspec.yaml"),
        "name: sample_dart\nenvironment:\n  sdk: '>=3.0.0 <4.0.0'\n\
         dependencies:\n  flutter_rust_bridge: 2.13.0\n",
    )
    .unwrap();

    let output = Command::new("flutter_rust_bridge_codegen")
        .args([
            "generate",
            "--rust-root",
            ".",
            "--rust-input",
            "crate",
            "--dart-output",
            "../lib/src/sample_bridge_generated",
            "--no-add-mod-to-lib",
            "--no-web",
            "--no-deps-check",
            "--no-dart-format",
            "--no-dart-fix",
            "--no-rust-format",
            "--stop-on-error",
        ])
        .current_dir(dart_root.join("rust"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "flutter_rust_bridge_codegen must accept the carried optional field:\n{}",
        output_text(&output)
    );
}
