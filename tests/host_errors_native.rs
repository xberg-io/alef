//! Compile the bindings the panic audit reads, load them into their hosts, and drive the calls that
//! used to panic: each raises the host's own error.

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

const CORE: &str = include_str!("fixtures/host_panics/native_core.rs");
/// Enums with a variant that exists only with the `turbo` feature.
const GATED_CORE: &str = include_str!("fixtures/gated_variants/core.rs");

const CONFIGURATION: &str = r#"
[workspace]
languages = ["node", "php", "ruby", "elixir", "python", "wasm"]

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.package_metadata]
authors = ["Sample Author"]
license = "MIT"
"#;

/// A hand-written `module_exports`, which napi allows once per addon.
const CONSUMER_MODULE_EXPORTS: &str = r#"
#[napi_derive::napi(module_exports)]
pub fn consumer_hook(mut exports: napi::bindgen_prelude::Object) -> napi::Result<()> {
    exports.set("consumerHook", true)
}
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn run(command: &mut Command) -> String {
    let output = command.output().expect("spawns");
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// Write the core crate and the binding crate of `language`, build the latter and return its
/// directory and library.
fn build(root: &Path, language: Language, backend: &dyn Backend) -> (PathBuf, PathBuf) {
    build_core(root, CORE, language, backend)
}

/// [`build`] for the core crate `core`.
fn build_core(root: &Path, core: &str, language: Language, backend: &dyn Backend) -> (PathBuf, PathBuf) {
    build_configured(root, core, CONFIGURATION, language, backend, &[])
}

/// [`build_core`] under `configuration`.
fn build_configured(
    root: &Path,
    core: &str,
    configuration: &str,
    language: Language,
    backend: &dyn Backend,
    features: &[&str],
) -> (PathBuf, PathBuf) {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, core);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [features]\nturbo = []\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(configuration).expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("ruby".into(), root.join("packages/ruby/ext/sample_core_rb/src"));
    config
        .output_paths
        .insert("elixir".into(), root.join("packages/elixir/native/sample_core_nif/src"));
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
    let manifest = manifests.remove(0);
    let directory = manifest.parent().expect("crate directory").to_path_buf();
    let mut content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        content.push_str("\n[workspace]\n");
    }
    if language == Language::Node && !content.contains("[build-dependencies]") {
        content.push_str("\n[build-dependencies]\nnapi-build = \"2\"\n");
        write(&directory.join("build.rs"), "fn main() { napi_build::setup(); }\n");
    }
    write(&manifest, &content);
    if language == Language::Node {
        let source = directory.join("src/lib.rs");
        let generated = std::fs::read_to_string(&source).expect("generated lib.rs");
        write(&source, &format!("{generated}{CONSUMER_MODULE_EXPORTS}"));
    }
    if language == Language::Php {
        write(
            &directory.join(".cargo/config.toml"),
            "[target.'cfg(target_os = \"macos\")']\nrustflags = [\"-C\", \"link-arg=-Wl,-undefined,dynamic_lookup\"]\n",
        );
    }
    let target = std::env::var_os("ALEF_HOST_ERRORS_TARGET_DIR")
        .map_or_else(|| root.join("target"), PathBuf::from)
        .join(format!("{language:?}"));
    run(Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .args(features)
        .current_dir(&directory)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", ""));
    let library = std::fs::read_dir(target.join("debug"))
        .expect("build output")
        .map(|entry| entry.expect("entry").path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == std::env::consts::DLL_EXTENSION)
        })
        .expect("the binding library");
    (directory, library)
}

#[test]
#[ignore = "requires Cargo NAPI dependencies and Node"]
fn node_bindings_raise_instead_of_panicking() {
    let root = tempfile::tempdir().expect("tempdir");
    let (binding, library) = build(root.path(), Language::Node, &NapiBackend);
    std::fs::copy(library, binding.join("index.node")).expect("addon");
    write(
        &binding.join("probe.cjs"),
        include_str!("fixtures/host_panics/node.cjs"),
    );
    assert_eq!(run(Command::new("node").arg("probe.cjs").current_dir(&binding)), "ok\n");
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn ruby_bindings_raise_instead_of_panicking() {
    let root = tempfile::tempdir().expect("tempdir");
    let (binding, library) = build(root.path(), Language::Ruby, &MagnusBackend);
    let extension = if cfg!(target_os = "macos") { "bundle" } else { "so" };
    std::fs::copy(library, binding.join(format!("sample_core_rb.{extension}"))).expect("extension");
    write(&binding.join("probe.rb"), include_str!("fixtures/host_panics/ruby.rb"));
    assert_eq!(
        run(Command::new("ruby")
            .args(["--disable-gems", "probe.rb"])
            .current_dir(&binding)),
        "ok\n"
    );
}

#[test]
#[ignore = "requires PHP development headers and the PHP executable"]
fn php_bindings_raise_instead_of_panicking() {
    let root = tempfile::tempdir().expect("tempdir");
    let (binding, library) = build(root.path(), Language::Php, &PhpBackend);
    write(
        &binding.join("probe.php"),
        include_str!("fixtures/host_panics/probe.php"),
    );
    let output = run(Command::new("php")
        .arg(format!("-dextension={}", library.display()))
        .arg("probe.php")
        .current_dir(&binding));
    assert_eq!(output, "ok\n");
}

#[test]
#[ignore = "requires Cargo Rustler dependencies and Elixir"]
fn elixir_bindings_compile_and_load() {
    let root = tempfile::tempdir().expect("tempdir");
    build(root.path(), Language::Elixir, &RustlerBackend);
}

/// Build the gated-variant bindings without the forwarded feature, then type-check them with the
/// default features, which include it: the declarations have to agree with every match arm either
/// way. Returns the build without it.
fn build_gated(root: &Path, language: Language, backend: &dyn Backend) -> (PathBuf, PathBuf) {
    let built = build_configured(
        root,
        GATED_CORE,
        CONFIGURATION,
        language,
        backend,
        &["--no-default-features"],
    );
    let target = std::env::var_os("ALEF_HOST_ERRORS_TARGET_DIR")
        .map_or_else(|| root.join("target"), PathBuf::from)
        .join(format!("{language:?}-default"));
    run(Command::new("cargo")
        .args(["check", "--quiet", "--manifest-path"])
        .arg(built.0.join("Cargo.toml"))
        .current_dir(&built.0)
        .env("CARGO_TARGET_DIR", &target)
        .env("RUSTC_WRAPPER", ""));
    built
}

#[test]
#[ignore = "requires Cargo NAPI dependencies and Node"]
fn node_rejects_a_variant_whose_feature_is_off() {
    let root = tempfile::tempdir().expect("tempdir");
    let (binding, library) = build_gated(root.path(), Language::Node, &NapiBackend);
    std::fs::copy(library, binding.join("index.node")).expect("addon");
    write(
        &binding.join("probe.cjs"),
        include_str!("fixtures/gated_variants/node.cjs"),
    );
    assert_eq!(run(Command::new("node").arg("probe.cjs").current_dir(&binding)), "ok\n");
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn ruby_rejects_a_variant_whose_feature_is_off() {
    let root = tempfile::tempdir().expect("tempdir");
    let (binding, library) = build_gated(root.path(), Language::Ruby, &MagnusBackend);
    let extension = if cfg!(target_os = "macos") { "bundle" } else { "so" };
    std::fs::copy(library, binding.join(format!("sample_core_rb.{extension}"))).expect("extension");
    write(
        &binding.join("probe.rb"),
        include_str!("fixtures/gated_variants/ruby.rb"),
    );
    assert_eq!(
        run(Command::new("ruby")
            .args(["--disable-gems", "probe.rb"])
            .current_dir(&binding)),
        "ok\n"
    );
}

#[test]
#[ignore = "requires Cargo Rustler, PyO3 and wasm-bindgen dependencies"]
fn gated_variant_declarations_compile_with_and_without_the_feature() {
    for (language, backend) in [
        (Language::Elixir, &RustlerBackend as &dyn Backend),
        (Language::Python, &Pyo3Backend),
        (Language::Wasm, &WasmBackend),
    ] {
        let root = tempfile::tempdir().expect("tempdir");
        build_gated(root.path(), language, backend);
    }
}

const VISITOR_BRIDGE: &str = r#"
[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "RenderOptions"
context_type = "NodeContext"
result_type = "VisitResult"
"#;

/// A unit-enum map key, and a visitor bridge on an infallible function whose options type has no serde
/// implementations and lives outside an `options` module.
#[test]
#[ignore = "requires Cargo Rustler dependencies and Elixir"]
fn elixir_map_key_and_visitor_shapes_compile() {
    let root = tempfile::tempdir().expect("tempdir");
    build_configured(
        root.path(),
        include_str!("fixtures/generator_shapes/visitor.rs"),
        &format!("{CONFIGURATION}{VISITOR_BRIDGE}"),
        Language::Elixir,
        &RustlerBackend,
        &[],
    );
}
