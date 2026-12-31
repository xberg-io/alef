//! A transparent string type declared in a private module and re-exported at the crate root must be
//! named by its public path. Compile the binding crate each backend generates against it.

use alef::backends::ffi::FfiBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::swift::SwiftBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"mod secret {
    #[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
    #[cfg_attr(alef, alef(transparent_string(from = "from_plain", into = "into_plain")))]
    pub struct SecretString(String);

    impl SecretString {
        pub fn from_plain(value: String) -> Self {
            Self(value)
        }
        pub fn into_plain(self) -> String {
            self.0
        }
    }
}
pub use secret::SecretString;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Credentials {
    pub token: SecretString,
    pub fallback: Option<SecretString>,
}

pub fn echo(value: SecretString) -> SecretString {
    value
}

pub fn describe(credentials: Credentials) -> Credentials {
    credentials
}
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn compile(language: Language, backend: &dyn Backend, target: Option<&str>) {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n\
         [lints.rust]\nunexpected_cfgs = { level = \"warn\", check-cfg = [\"cfg(alef)\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ffi\", \"wasm\", \"swift\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    // The Swift binding crate depends on the C FFI crate.
    if language == Language::Swift {
        let ffi = alef::scaffold::scaffold(&api, &config, &[Language::Ffi]).expect("scaffolds the FFI crate");
        let sources = FfiBackend
            .generate_bindings(&api, &config)
            .expect("generates the FFI crate");
        for file in ffi.into_iter().chain(sources) {
            write(&root.join(&file.path), &file.content);
        }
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
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let output = std::env::var_os("ALEF_TRANSPARENT_STRING_TARGET_DIR")
        .map_or_else(|| root.join("target"), std::path::PathBuf::from)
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

#[test]
#[ignore = "requires Cargo swift-bridge dependencies"]
fn should_compile_the_swift_binding_when_a_transparent_string_is_reexported() {
    compile(Language::Swift, &SwiftBackend, None);
}

#[test]
#[ignore = "requires Cargo PyO3 dependencies and Python"]
fn should_compile_the_python_binding_when_a_transparent_string_is_reexported() {
    compile(Language::Python, &Pyo3Backend, None);
}

#[test]
#[ignore = "requires Cargo NAPI dependencies"]
fn should_compile_the_node_binding_when_a_transparent_string_is_reexported() {
    compile(Language::Node, &NapiBackend, None);
}

#[test]
#[ignore = "requires Cargo wasm-bindgen dependencies and the wasm32 target"]
fn should_compile_the_wasm_binding_when_a_transparent_string_is_reexported() {
    compile(Language::Wasm, &WasmBackend, Some("wasm32-unknown-unknown"));
}
