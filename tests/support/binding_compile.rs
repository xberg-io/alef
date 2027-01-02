//! `cargo check` of the binding crate a backend generates for a core source file.

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

/// Write the core crate and the binding crate of `language`, and return the latter's manifest.
pub fn generate(root: &Path, language: Language, backend: &dyn Backend, core: &str) -> PathBuf {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, core);
    // A core that gates anything on `turbo` declares the feature.
    let features = if core.contains("feature = \"turbo\"") {
        "[features]\nturbo = []\n"
    } else {
        ""
    };
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        &format!(
            "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
             [dependencies]\nserde = {{ version = \"1\", features = [\"derive\", \"rc\"] }}\n\
             ahash = \"0.8\"\nserde_json = \"1\"\n{features}"
        ),
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample-core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ruby\", \"php\", \"wasm\", \"r\", \"elixir\", \"dart\", \
         \"ffi\", \"jni\", \"kotlin_android\", \"swift\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("ruby".into(), root.join("packages/ruby/ext/sample_core_rb/src"));
    config
        .output_paths
        .insert("r".into(), root.join("packages/r/src/rust/src"));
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
    // The Swift crate depends on the C one.
    if language == Language::Swift {
        let ffi = alef::scaffold::scaffold(&api, &config, &[Language::Ffi]).expect("scaffolds");
        let ffi_bindings = FfiBackend.generate_bindings(&api, &config).expect("generates");
        for file in ffi.into_iter().chain(ffi_bindings) {
            write(&root.join(&file.path), &file.content);
        }
        // The fixture keeps the core crate under `crates/`, not at the root.
        let content = std::fs::read_to_string(&manifests[0]).expect("manifest");
        write(
            &manifests[0],
            &content.replace("path = \"../../..\"", "path = \"../../../crates/sample-core\""),
        );
    }
    if language == Language::Dart {
        let content = std::fs::read_to_string(&manifests[0]).expect("manifest");
        write(
            &manifests[0],
            &content.replace("path = \"../../..\"", "path = \"../../../crates/sample-core\""),
        );
    }
    manifests.remove(0)
}

/// Generate the binding of `language` over `core` and `cargo check` it.
pub fn compile(language: Language, backend: &dyn Backend, core: &str, target: Option<&str>) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), language, backend, core);
    // flutter_rust_bridge writes this module; the crate type-checks without its glue.
    if language == Language::Dart {
        write(&manifest.with_file_name("src").join("frb_generated.rs"), "");
    }
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    // The Rustler scaffold declares its own workspace.
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let output = std::env::var_os("ALEF_BINDING_COMPILE_TARGET_DIR")
        .map_or_else(|| root.path().join("target"), PathBuf::from)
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
