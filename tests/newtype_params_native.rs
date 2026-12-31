//! Functions and methods taking a tuple newtype inside a slice or list. Compile the binding crate each
//! backend generates for them.

use alef::backends::dart::DartBackend;
use alef::backends::extendr::ExtendrBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::jni::JniBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::rustler::RustlerBackend;
use alef::backends::swift::SwiftBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/newtype_params/core.rs");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

/// Write the core crate and the binding crate of `language`, and return the latter's manifest.
fn generate(root: &Path, language: Language, backend: &dyn Backend) -> PathBuf {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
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

fn compile(language: Language, backend: &dyn Backend, target: Option<&str>) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), language, backend);
    // flutter_rust_bridge writes this module; the crate type-checks without its glue.
    if language == Language::Dart {
        write(&manifest.with_file_name("src").join("frb_generated.rs"), "");
    }
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    // The Rustler scaffold declares its own workspace.
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let output = std::env::var_os("ALEF_NEWTYPE_PARAMS_TARGET_DIR")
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

macro_rules! compile_tests {
    ($($name:ident: $language:ident, $backend:expr, $target:expr, $needs:literal;)*) => {
        $(
            #[test]
            #[ignore = $needs]
            fn $name() {
                compile(Language::$language, &$backend, $target);
            }
        )*
    };
}

compile_tests! {
    should_compile_the_python_binding: Python, Pyo3Backend, None, "requires Cargo PyO3 dependencies and Python";
    should_compile_the_node_binding: Node, NapiBackend, None, "requires Cargo NAPI dependencies";
    should_compile_the_ruby_binding: Ruby, MagnusBackend, None, "requires Ruby with development headers";
    should_compile_the_php_binding: Php, PhpBackend, None, "requires PHP with development headers";
    should_compile_the_wasm_binding: Wasm, WasmBackend, Some("wasm32-unknown-unknown"), "requires the wasm32 target";
    should_compile_the_r_binding: R, ExtendrBackend, None, "requires R with development headers";
    should_compile_the_dart_binding: Dart, DartBackend, None, "requires Cargo flutter_rust_bridge dependencies";
    should_compile_the_elixir_binding: Elixir, RustlerBackend, None, "requires Cargo Rustler dependencies";
    should_compile_the_c_binding: Ffi, FfiBackend, None, "requires Cargo FFI dependencies";
    should_compile_the_jni_binding: Jni, JniBackend, None, "requires Cargo JNI dependencies";
    should_compile_the_swift_binding: Swift, SwiftBackend, None, "requires Cargo swift-bridge dependencies";
}
