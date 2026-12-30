//! Regression tests for Dart FRB generation with a carried skipped `Option<T>` field.
//!
//! flutter_rust_bridge rejects `Option<Option<T>>` without indirection. The Dart mirror must
//! encode a carried optional core field in a FRB-safe shape while preserving the three states
//! (not carried, carried `None`, carried `Some(value)`).

use std::path::Path;
use std::process::{Command, Output};

/// Every carried shape whose mirror form differs from the core form.
const SHAPES: &str = r#"
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Deep {
    pub delay: std::time::Duration,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Inner {
    pub kind: String,
    pub wait: std::time::Duration,
    pub at: std::path::PathBuf,
    pub until: Option<std::time::Duration>,
    pub deep: Deep,
    pub r#type: std::time::Duration,
}

/// Holds the name the storage struct of `Inner` would take.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct AlefCarriedInner {
    pub tag: String,
}

pub fn tag(value: AlefCarriedInner) -> AlefCarriedInner {
    value
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Shapes {
    pub name: String,
    #[cfg_attr(alef, alef(skip))]
    pub twice: Option<Option<String>>,
    #[cfg_attr(alef, alef(skip))]
    pub elapsed: std::time::Duration,
    #[cfg_attr(alef, alef(skip))]
    pub delays: Vec<std::time::Duration>,
    #[cfg_attr(alef, alef(skip))]
    pub maybe_delays: Option<Vec<std::time::Duration>>,
    #[cfg_attr(alef, alef(skip))]
    pub holes: Vec<Option<std::time::Duration>>,
    #[cfg_attr(alef, alef(skip))]
    pub dir: std::path::PathBuf,
    #[cfg_attr(alef, alef(skip))]
    pub dirs: Option<Vec<std::path::PathBuf>>,
    #[cfg_attr(alef, alef(skip))]
    pub letters: Vec<char>,
    #[cfg_attr(alef, alef(skip))]
    pub counts: Option<Vec<u32>>,
    #[cfg_attr(alef, alef(skip))]
    pub grid: Vec<Vec<u16>>,
    #[cfg_attr(alef, alef(skip))]
    pub nested: Option<Option<Inner>>,
}

/// A `Drop` owner: no field may be moved out of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Guard {
    pub tick: u64,
    #[cfg_attr(alef, alef(skip))]
    pub hidden: String,
}

impl Drop for Guard {
    fn drop(&mut self) {}
}

pub fn echo(shapes: Shapes) -> Shapes {
    shapes
}

pub fn keep(guard: Guard) -> Guard {
    guard
}
"#;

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

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "sample"
core_import = "sample"
sources = ["src/lib.rs"]
version_from = "Cargo.toml"
"#;

fn fixture() -> tempfile::TempDir {
    fixture_for(CORE)
}

fn fixture_for(core: &str) -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("src")).unwrap();
    std::fs::write(
        root.path().join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [lints.rust]\nunexpected_cfgs = { level = \"warn\", check-cfg = [\"cfg(alef)\"] }\n",
    )
    .unwrap();
    std::fs::write(root.path().join("src/lib.rs"), core).unwrap();
    std::fs::write(
        root.path().join("alef.toml"),
        ALEF_CONFIG.replace("__ALEF_VERSION__", env!("CARGO_PKG_VERSION")),
    )
    .unwrap();
    std::fs::write(root.path().join("LICENSE"), "license text\n").expect("write LICENSE");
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
        lib.contains("__alef_carried_dir: Option<Vec<u8>>,"),
        "frb_generated.rs does not import std paths, so a carried path is stored as its bytes:\n{lib}"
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
    for core in [CORE, SHAPES] {
        assert_frb_accepts(core);
    }
}

fn assert_frb_accepts(core: &str) {
    let root = fixture_for(core);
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

/// The generated mirror item starting at `marker`, without its `#[frb(..)]` attributes.
#[cfg(unix)]
fn extract_item(lib: &str, marker: &str) -> String {
    let start = lib.find(marker).unwrap_or_else(|| panic!("`{marker}` missing:\n{lib}"));
    let end = lib[start..].find("\n}\n").expect("closing brace") + start + 3;
    lib[start..end]
        .lines()
        .filter(|line| !line.trim_start().starts_with("#[frb"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Compile the generated mirror structs and conversions against the core types and round-trip
/// values that a lossy or type-incorrect storage encoding cannot preserve.
#[cfg(unix)]
#[test]
fn every_carried_shape_compiles_and_round_trips_losslessly() {
    let root = fixture_for(SHAPES);
    let lib = generate_rust_only(root.path());
    let mut items: Vec<String> = ["Deep", "Inner", "Shapes", "Guard"]
        .iter()
        .flat_map(|name| {
            [
                format!("pub struct {name} {{"),
                format!("impl From<sample::{name}> for {name} {{"),
                format!("impl From<{name}> for sample::{name} {{"),
            ]
        })
        .chain([("Deep", "AlefCarriedDeep"), ("Inner", "AlefCarriedInner2")].iter().flat_map(|(name, storage)| {
            [
                format!("pub struct {storage} {{"),
                format!("impl From<sample::{name}> for {storage} {{"),
                format!("impl From<{storage}> for sample::{name} {{"),
            ]
        }))
        // The source type keeps its mirror struct beside the storage struct of `Inner`.
        .chain(["pub struct AlefCarriedInner {".to_string()])
        // Only the types a carried field reaches need a lossless storage struct.
        .filter(|marker| lib.contains(marker.as_str()) || !marker.contains("AlefCarriedDeep"))
        .map(|marker| extract_item(&lib, &marker))
        .collect();
    items.extend(
        ["fn __alef_path_into_bytes(", "fn __alef_path_from_bytes("]
            .iter()
            .filter(|marker| lib.contains(*marker))
            .map(|marker| {
                let start = lib.find(marker).unwrap();
                let end = lib[start..].find("\n}\n").unwrap() + start + 3;
                lib[start..end].to_string()
            }),
    );
    let core = SHAPES.replace("#[cfg_attr(alef, alef(skip))]", "");
    let source = format!(
        r#"
mod sample {{
{core}
}}

{items}

fn main() {{
    use std::{{ffi::OsStr, os::unix::ffi::OsStrExt, path::PathBuf, time::Duration}};
    let raw = || PathBuf::from(OsStr::from_bytes(b"/tmp/\xff\xfe"));
    let tiny = Duration::new(u64::MAX, 999_999_999);
    let inner = sample::Inner {{
        kind: "k".to_string(),
        wait: Duration::from_nanos(1),
        at: raw(),
        until: Some(Duration::from_nanos(3)),
        deep: sample::Deep {{ delay: Duration::from_nanos(5) }},
        r#type: Duration::from_nanos(9),
    }};
    let guard = sample::Guard {{ tick: 7, hidden: "h".to_string() }};
    assert_eq!(sample::Guard::from(Guard::from(guard.clone())), guard);
    for (twice, nested) in [(None, None), (Some(None), Some(None)), (Some(Some("x".to_string())), Some(Some(inner.clone())))] {{
        let core = sample::Shapes {{
            name: "n".to_string(),
            twice,
            elapsed: Duration::from_nanos(1),
            delays: vec![tiny, Duration::from_nanos(1)],
            maybe_delays: Some(vec![tiny]),
            holes: vec![None, Some(tiny)],
            dir: raw(),
            dirs: Some(vec![raw()]),
            letters: vec!['a', 'é'],
            counts: Some(vec![u32::MAX]),
            grid: vec![vec![u16::MAX], vec![]],
            nested,
        }};
        assert_eq!(sample::Shapes::from(Shapes::from(core.clone())), core);
    }}
    println!("round_trip_ok");
}}
"#,
        items = items.join("\n\n"),
    );
    let probe = root.path().join("probe.rs");
    let binary = root.path().join("probe");
    std::fs::write(&probe, source).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024", "-A", "warnings"])
        .arg(&probe)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(compile.status.success(), "{}\n{lib}", output_text(&compile));
    let run = Command::new(&binary).output().unwrap();
    assert!(run.status.success(), "{}", output_text(&run));
    assert!(String::from_utf8_lossy(&run.stdout).contains("round_trip_ok"));
}
