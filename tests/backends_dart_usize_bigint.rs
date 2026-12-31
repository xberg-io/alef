use alef::backends::dart::DartBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::NewAlefConfig;
use alef::snippets::validators::{CapturedStreams, run_command_streams};
use quote::ToTokens;
use std::path::Path;

#[path = "support/dart_sdk.rs"]
mod dart_sdk;
#[path = "support/mise_task.rs"]
mod mise_task;

const CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub size: usize,
    pub optional: Option<usize>,
    pub values: Vec<usize>,
    pub named: std::collections::HashMap<String, usize>,
    pub offset: isize,
}
pub fn echo_size(value: usize) -> usize { value }
pub fn echo_optional(value: Option<usize>) -> Option<usize> { value }
pub fn echo_values(values: Vec<usize>) -> Vec<usize> { values }
pub fn echo_offset(value: isize) -> isize { value }
pub fn echo_limits(limits: Limits) -> Limits { limits }

pub struct Store { sizes: Vec<usize> }
impl Store {
    pub fn count(&self) -> usize { self.sizes.len() }
    pub fn first(&self) -> Option<usize> { self.sizes.first().copied() }
    pub fn all(&self) -> Vec<usize> { self.sizes.clone() }
}
"#;

fn generated(root: &Path) -> Vec<GeneratedFile> {
    generated_with(root, "")
}

fn generated_with(root: &Path, dart_config: &str) -> Vec<GeneratedFile> {
    let source = root.join("core/src/lib.rs");
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, CORE).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    assert_eq!(api.functions.len(), 5);
    let manifest =
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n";
    let config: NewAlefConfig = toml::from_str(&format!("{manifest}{dart_config}")).unwrap();
    let config = config.resolve().unwrap().remove(0);
    DartBackend.generate_bindings(&api, &config).unwrap()
}

fn emitted(suffix: &str) -> String {
    let directory = tempfile::tempdir().unwrap();
    generated(directory.path())
        .into_iter()
        .find(|file| file.path.ends_with(suffix))
        .unwrap()
        .content
}

#[test]
fn should_mirror_usize_fields_as_u64_and_keep_isize_signed() {
    let parsed = syn::parse_file(&emitted("rust/src/lib.rs")).unwrap();
    let record = parsed
        .items
        .iter()
        .find_map(|item| match item {
            syn::Item::Struct(item) if item.ident == "Limits" => Some(item),
            _ => None,
        })
        .unwrap();
    let types = record
        .fields
        .iter()
        .map(|field| field.ty.to_token_stream().to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        types,
        [
            "u64",
            "Option < u64 >",
            "Vec < u64 >",
            "std :: collections :: HashMap < String , u64 >",
            "i64",
        ]
    );
}

#[test]
fn should_carry_usize_arguments_and_results_as_u64_and_check_them_on_the_way_in() {
    let source = emitted("rust/src/lib.rs");
    let parsed = syn::parse_file(&source).unwrap();
    let mut checked = 0;
    for item in &parsed.items {
        let syn::Item::Fn(item) = item else { continue };
        let expected = match item.sig.ident.to_string().as_str() {
            "echo_size" => "u64",
            "echo_optional" => "Option < u64 >",
            "echo_values" => "Vec < u64 >",
            "echo_offset" => "i64",
            _ => continue,
        };
        let syn::FnArg::Typed(argument) = item.sig.inputs.first().unwrap() else {
            panic!("free argument")
        };
        assert_eq!(argument.ty.to_token_stream().to_string(), expected);
        let body = item.block.to_token_stream().to_string().replace(' ', "");
        let target = if expected == "i64" { "isize" } else { "usize" };
        assert!(body.contains(&format!("{target}::try_from")), "{body}");
        checked += 1;
    }
    assert_eq!(checked, 4);
}

#[test]
fn should_type_the_dart_facade_with_bigint_for_usize_and_int_for_isize() {
    let facade = emitted("lib/src/size_sample.dart");
    assert!(facade.contains("BigInt value"), "{facade}");
    assert!(facade.contains("BigInt? value"), "{facade}");
    assert!(facade.contains("Uint64List values"), "{facade}");
    assert!(facade.contains("int value"), "{facade}");
}

#[test]
fn should_widen_usize_results_of_opaque_methods() {
    let source = emitted("rust/src/lib.rs")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("");
    for conversion in ["vasu64", "v.map(|x|xasu64)", "v.into_iter().map(|x|xasu64)"] {
        assert!(source.contains(conversion), "missing {conversion}: {source}");
    }
}

fn ffi_dart(root: &Path) -> String {
    generated_with(root, "[crates.dart]\nstyle = \"ffi\"\n")
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("_ffi.dart"))
        .unwrap()
        .content
}

#[test]
fn should_type_usize_as_bigint_and_keep_isize_an_int_in_the_dart_ffi_style() {
    let directory = tempfile::tempdir().unwrap();
    let dart = ffi_dart(directory.path());
    assert!(dart.contains("BigInt echoSize(BigInt value)"), "{dart}");
    assert!(dart.contains("int echoOffset(int value)"), "{dart}");
    assert!(dart.contains("required BigInt size"), "{dart}");
}

#[test]
fn should_build_a_recorded_usize_constructor_default_in_dart() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(
        &source,
        r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
#[alef(legacy_constructor_fields = ["enabled"])]
pub struct Options { pub enabled: bool, pub limit: usize }
impl Default for Options { fn default() -> Self { Self { enabled: false, limit: 7 } } }
pub fn run(options: Options) -> usize { options.limit }
"#,
    )
    .unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let files = DartBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap();
    let mirror = &files
        .iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content;
    let frb_class = "class Options {\n  final BigInt limit;\n\n  const Options({\n    required this.enabled,\n    required this.limit,\n  });\n}\n";
    let rewritten = alef::backends::dart::apply_constructor_defaults(frb_class, mirror).unwrap();
    assert!(rewritten.contains("limit = limit ?? BigInt.from(7)"), "{rewritten}");
}

fn successful(root: &Path, name: &str, arguments: &[&str]) -> CapturedStreams {
    let mut command = mise_task::mise_run(root, name);
    command
        .args(arguments)
        .env("RUSTC_WRAPPER", "")
        .env("CARGO_TARGET_DIR", root.join("rust/target"));
    dart_sdk::forward_machine_caches(&mut command);
    let output = run_command_streams(&mut command, 600).unwrap();
    assert!(output.success, "{name}: {}\n{}", output.stdout, output.stderr);
    output
}

/// A returned struct field and a call argument at 2^53 + 1, `i64::MAX` + 1 and `usize::MAX`, through
/// flutter_rust_bridge's native codec (#1386).
#[test]
#[ignore = "requires pinned FRB 2.13, Dart 3.13.7 and native Rust toolchains"]
fn usize_fields_and_arguments_round_trip_at_full_width_through_actual_frb() {
    const CASES: &str = include_str!("fixtures/dart_usize_roundtrip/core.rs");
    let directory = tempfile::Builder::new().prefix("alef-dart-usize-").tempdir().unwrap();
    let root = directory.path();
    // The package manifests are the stream fixtures', which name the crate `stream-sample`. ~keep
    for (name, content) in [
        ("core/src/lib.rs", CASES),
        (
            "core/Cargo.toml",
            include_str!("fixtures/dart_stream_errors/core_Cargo.toml"),
        ),
        (
            "rust/Cargo.toml",
            include_str!("fixtures/dart_stream_errors/bridge_Cargo.toml"),
        ),
        ("mise.toml", include_str!("fixtures/dart_stream_errors/mise.toml")),
        ("mise.lock", include_str!("fixtures/dart_stream_errors/mise.lock")),
        ("pubspec.yaml", include_str!("fixtures/dart_stream_errors/pubspec.yaml")),
        ("check.dart", include_str!("fixtures/dart_usize_roundtrip/check.dart")),
    ] {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    dart_sdk::assert_pinned_sdk(&successful(root, "sdk", &[]), "usize_roundtrip");

    let api =
        alef::extract::extractor::extract(&[&root.join("core/src/lib.rs")], "stream-sample", "1.0.0", None).unwrap();
    assert_eq!(api.functions.len(), 3);
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"stream-sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let bridge = DartBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap();
    std::fs::create_dir_all(root.join("rust/src")).unwrap();
    std::fs::write(root.join("rust/src/lib.rs"), bridge.content).unwrap();

    successful(root, "setup", &[]);
    successful(root, "generate", &[]);
    successful(root, "build", &[]);
    let native = root.join("rust/target/debug").join(format!(
        "{}stream_sample_dart{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ));
    let output = successful(root, "test", &["--", native.to_str().unwrap()]);
    assert_eq!(
        output.stdout.matches("usize_roundtrip_cases=9").count(),
        1,
        "{}",
        output.stdout
    );
}

const EXTENDED_OPTIONS: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
#[alef(legacy_constructor_fields = ["enabled"])]
pub struct Options { pub enabled: bool, pub limit: usize, pub extra: Option<usize> }
impl Default for Options { fn default() -> Self { Self { enabled: false, limit: 7, extra: Some(9) } } }
"#;

#[test]
fn should_fall_back_only_for_a_required_big_int_extension_in_the_dart_ffi_style() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, EXTENDED_OPTIONS).unwrap();
    let api = alef::extract::extractor::extract(&[&source], "size-sample", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.dart]\nstyle = \"ffi\"\n",
    )
    .unwrap();
    let dart = DartBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap()
        .into_iter()
        .map(|file| file.content)
        .collect::<String>();
    assert!(dart.contains("limit = limit ?? BigInt.from(7)"), "{dart}");
    assert!(!dart.contains("extra ??"), "an explicit null must stay null: {dart}");
}

/// Stands in for the C library: the symbols the generated `dart:ffi` calls look up.
const FFI_STUB: &str = r#"
#[no_mangle]
pub extern "C" fn size_sample_echo_size(value: usize) -> usize { value }
#[no_mangle]
pub extern "C" fn size_sample_echo_wide(value: u64) -> u64 { value }
#[no_mangle]
pub extern "C" fn size_sample_or_largest(value: usize) -> usize { value }
#[no_mangle]
pub extern "C" fn size_sample_or_widest(value: u64) -> u64 { value }
#[no_mangle]
pub extern "C" fn size_sample_or_narrow(value: u32) -> u32 { value }
#[no_mangle]
pub extern "C" fn size_sample_or_signed(value: isize) -> isize { value }
#[no_mangle]
pub extern "C" fn size_sample_or_long(value: i64) -> i64 { value }
#[no_mangle]
pub extern "C" fn size_sample_or_ratio(value: f64) -> f64 { value }
#[no_mangle]
pub extern "C" fn size_sample_flag_code(value: i32) -> i32 { value }
#[no_mangle]
pub extern "C" fn size_sample_largest(_present: u32) -> usize { usize::MAX }
#[no_mangle]
pub extern "C" fn size_sample_largest_has_result(present: u32) -> i32 { present as i32 }
#[no_mangle]
pub extern "C" fn size_sample_last_error_code() -> i32 { 0 }
"#;

/// The `dart:ffi` style passes `size_t` and `uint64_t` as `int`: the same bits, which Dart reads as
/// signed. Full-width values must cross as unsigned `BigInt` and out-of-range ones must be refused.
#[test]
#[ignore = "requires Dart, cached Pub dependencies and rustc"]
fn usize_and_u64_cross_the_dart_ffi_style_unsigned() {
    const CORE: &str = r#"
pub fn echo_size(value: usize) -> usize { value }
pub fn echo_wide(value: u64) -> u64 { value }
pub fn largest(present: u32) -> Option<usize> { (present != 0).then_some(usize::MAX) }
pub fn or_largest(value: Option<usize>) -> usize { value.unwrap_or(usize::MAX) }
pub fn or_widest(value: Option<u64>) -> u64 { value.unwrap_or(u64::MAX) }
pub fn or_narrow(value: Option<u32>) -> u32 { value.unwrap_or(u32::MAX) }
pub fn or_signed(value: Option<isize>) -> isize { value.unwrap_or(isize::MAX) }
pub fn or_long(value: Option<i64>) -> i64 { value.unwrap_or(i64::MAX) }
pub fn or_ratio(value: Option<f64>) -> f64 { value.unwrap_or(f64::NAN) }
pub fn flag_code(value: Option<bool>) -> i32 { value.map_or(-1, i32::from) }
"#;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("lib.rs"), format!("{CORE}{EXTENDED_OPTIONS}")).unwrap();
    let api = alef::extract::extractor::extract(&[&root.join("lib.rs")], "size-sample", "1.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"size-sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.dart]\nstyle = \"ffi\"\n",
    )
    .unwrap();
    let files = DartBackend
        .generate_bindings(&api, &config.resolve().unwrap().remove(0))
        .unwrap();
    let generated = files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("_ffi.dart"))
        .unwrap();
    // A hardened Dart VM refuses the bare library name, so the probe loads it by path.
    let library = format!(
        "{}size_sample_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let path = root.join(&library).display().to_string().replace('\\', "/");
    let dart = generated
        .content
        .replace(&format!("return '{library}';"), &format!("return '{path}';"));
    assert!(dart.contains(&path), "the loader names another library:\n{dart}");
    for (name, content) in [
        ("lib/size_sample_ffi.dart", dart.as_str()),
        ("stub.rs", FFI_STUB),
        (
            "check.dart",
            include_str!("fixtures/dart_usize_roundtrip/ffi_check.dart"),
        ),
        (
            "pubspec.yaml",
            include_str!("fixtures/dart_usize_roundtrip/ffi_pubspec.yaml"),
        ),
    ] {
        let destination = root.join(name);
        std::fs::create_dir_all(destination.parent().unwrap()).unwrap();
        std::fs::write(destination, content).unwrap();
    }
    let run = |program: &str, arguments: &[&str]| {
        let output = std::process::Command::new(program)
            .args(arguments)
            .current_dir(root)
            .output()
            .unwrap_or_else(|error| panic!("{program}: {error}"));
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{program} {arguments:?}:\n{stdout}\n{}\n{dart}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    };
    run(
        "rustc",
        &["--edition=2021", "--crate-type=cdylib", "stub.rs", "-o", &library],
    );
    run("dart", &["pub", "get"]);
    // The data classes are `@freezed`, so their parts have to be built.
    run("dart", &["run", "build_runner", "build"]);
    let stdout = run("dart", &["run", "check.dart"]);
    assert_eq!(stdout.matches("usize_ffi_cases=32").count(), 1, "{stdout}");
}
