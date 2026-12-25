//! Functions borrowing an opaque handle, plain (`Arc<T>`) or locked (`Arc<Mutex<T>>`), required or
//! optional. Compile the binding crate each backend generates for them, and drive the Python one.

use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/opaque_borrow/core.rs");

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
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ruby\", \"php\", \"wasm\"]\n[[crates]]\n\
         name = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("ruby".into(), root.join("packages/ruby/ext/sample_core_rb/src"));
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

fn compile(language: Language, backend: &dyn Backend, target: Option<&str>) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), language, backend);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    write(&manifest, &format!("{content}\n[workspace]\n"));
    let output = std::env::var_os("ALEF_OPAQUE_BORROW_TARGET_DIR")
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

/// Run it: a handle named twice in one call, the receiver among them, must be locked once.
#[test]
#[ignore = "requires Cargo PyO3 dependencies and Python"]
fn should_return_without_deadlock_when_one_locked_handle_is_passed_twice_from_python() {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), Language::Python, &Pyo3Backend);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    write(&manifest, &format!("{content}\n[workspace]\n"));
    let target = std::env::var_os("ALEF_OPAQUE_BORROW_TARGET_DIR")
        .map_or_else(|| root.path().join("target"), PathBuf::from)
        .join("PythonRuntime");
    let build = Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .env("PYO3_BUILD_EXTENSION_MODULE", "1")
        // An extension module leaves the interpreter's symbols to be resolved at load time.
        .env(
            "RUSTFLAGS",
            if cfg!(target_os = "macos") {
                "-Clink-arg=-undefined -Clink-arg=dynamic_lookup"
            } else {
                ""
            },
        )
        .output()
        .expect("spawns cargo");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let library = std::fs::read_dir(target.join("debug"))
        .expect("build output")
        .map(|entry| entry.expect("entry").path())
        .find(|path| {
            path.extension()
                .is_some_and(|ext| ext == std::env::consts::DLL_EXTENSION)
        })
        .expect("the extension library");
    let module = std::fs::read_to_string(&manifest)
        .expect("manifest")
        .split("[lib]")
        .nth(1)
        .and_then(|lib| lib.split("name = \"").nth(1))
        .and_then(|name| name.split('"').next())
        .expect("library name")
        .to_owned();
    std::fs::copy(library, root.path().join(format!("{module}.so"))).expect("extension");
    write(
        &root.path().join("probe.py"),
        &format!(
            "import {module} as m\n\
             a, b = m.open_counter(), m.open_counter()\n\
             a.bump(); a.bump(); b.bump()\n\
             assert m.total(a, b) == 3 and m.total(a, a) == 4\n\
             assert m.total_maybe(a, a) == 202 and m.total_maybe(a, None) == 200\n\
             assert a.plus(a) == 202 and a.plus(b) == 201\n\
             assert a.plus_maybe(a) == 202 and a.plus_maybe(None) == 200\n\
             assert m.peek(a) == 2 and m.peek_maybe(b) == 1 and m.peek_maybe(None) == 0\n\
             print('ok')\n"
        ),
    );
    let probe = Command::new("python3")
        .arg("probe.py")
        .current_dir(root.path())
        .output()
        .expect("spawns python");
    assert_eq!(
        String::from_utf8_lossy(&probe.stdout),
        "ok\n",
        "{}: {}",
        probe.status,
        String::from_utf8_lossy(&probe.stderr)
    );
}

#[test]
#[ignore = "requires Cargo PyO3 dependencies and Python"]
fn should_compile_the_python_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Python, &Pyo3Backend, None);
}

#[test]
#[ignore = "requires Cargo NAPI dependencies"]
fn should_compile_the_node_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Node, &NapiBackend, None);
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_the_ruby_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Ruby, &MagnusBackend, None);
}

#[test]
#[ignore = "requires PHP with development headers"]
fn should_compile_the_php_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Php, &PhpBackend, None);
}

#[test]
#[ignore = "requires the wasm32 target"]
fn should_compile_the_wasm_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Wasm, &WasmBackend, Some("wasm32-unknown-unknown"));
}
