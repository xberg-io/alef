//! Functions borrowing an opaque handle, plain (`Arc<T>`) or locked (`Arc<Mutex<T>>`), required or
//! optional, from functions, methods and trait bridge functions. Compile the binding crate each backend
//! generates for them, and drive the Python one.

use alef::backends::extendr::ExtendrBackend;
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

const CORE: &str = include_str!("fixtures/opaque_borrow/core.rs");
/// Rustler shares every handle immutably, so it refuses these.
const MUTABLE: &str = include_str!("fixtures/opaque_borrow/mutable.rs");
const BRIDGE: &str = include_str!("fixtures/opaque_borrow/bridge.rs");
const BRIDGE_CONFIG: &str = "[[crates.trait_bridges]]\ntrait_name = \"Visitor\"\ntype_alias = \"VisitorHandle\"\n\
     param_name = \"visitor\"\ncontext_type = \"NodeContext\"\nresult_type = \"VisitResult\"\n\
     [crates.ruby]\nexclude_types = [\"VisitorHandle\"]\n";
/// Only Python swaps in `tokio::sync::Mutex` for a type whose `&mut self` methods are all async.
const PYTHON_ONLY: &str = include_str!("fixtures/opaque_borrow/python.rs");
/// The R wrappers have their own static, async and JSON-bridged parameter typing.
const R_ONLY: &str = include_str!("fixtures/opaque_borrow/r.rs");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

#[derive(Clone, Copy, PartialEq)]
enum Fixture {
    Borrows,
    TraitBridge,
}

/// Write the core crate and the binding crate of `language`, and return the latter's manifest.
fn generate(root: &Path, language: Language, backend: &dyn Backend, fixture: Fixture) -> PathBuf {
    let source = root.join("crates/sample-core/src/lib.rs");
    let mutable = if language == Language::Elixir { "" } else { MUTABLE };
    let extra = match language {
        Language::Python => PYTHON_ONLY,
        Language::R => R_ONLY,
        _ => "",
    };
    let (core, bridge_config) = match fixture {
        Fixture::Borrows => (format!("{CORE}{mutable}{extra}"), ""),
        Fixture::TraitBridge => (BRIDGE.to_owned(), BRIDGE_CONFIG),
    };
    write(&source, &core);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"python\", \"node\", \"ruby\", \"php\", \"wasm\", \"r\", \"elixir\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n{bridge_config}"
    ))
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
    manifests.remove(0)
}

fn compile(language: Language, backend: &dyn Backend, fixture: Fixture, target: Option<&str>) {
    let root = tempfile::tempdir().expect("tempdir");
    let manifest = generate(root.path(), language, backend, fixture);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    // The Rustler scaffold declares its own workspace.
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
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
    let manifest = generate(root.path(), Language::Python, &Pyo3Backend, Fixture::Borrows);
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
            "import asyncio, {module} as m\n\
             a, b = m.open_counter(), m.open_counter()\n\
             a.bump(); a.bump(); b.bump()\n\
             assert m.total(a, b) == 3 and m.total(a, a) == 4\n\
             assert m.total_maybe(a, a) == 202 and m.total_maybe(a, None) == 200\n\
             assert a.plus(a) == 202 and a.plus(b) == 201\n\
             assert a.plus_maybe(a) == 202 and a.plus_maybe(None) == 200\n\
             assert m.peek(a) == 2 and m.peek_maybe(b) == 1 and m.peek_maybe(None) == 0\n\
             assert m.pair(a, b) == 201 and m.pair(a, a) == 202\n\
             assert a.merge(a) == 202 and a.merge(b) == 201\n\
             for call in (lambda: a.absorb(a), lambda: a.absorb_maybe(a)):\n    \
             try:\n        call()\n    except RuntimeError as error:\n        \
             assert 'called on' in str(error)\n    else:\n        raise AssertionError('absorbed itself')\n\
             a.absorb(b)\n\
             assert a.hits() == 3 and a.absorb_maybe(None) == 3\n\
             t, c = m.open_tally(), m.open_counter()\n\
             t.add()\n\
             assert t.plus(t) == 101 and m.tally_total(t, t) == 2 and m.mixed(c, t) == 1\n\
             assert m.mixed_back(t, c) == 100 and t.count_with(c) == 1\n\
             f = m.open_feed()\n\
             assert f.items() == 0 and f.plus(f) == 0 and m.feed_total(f, f) == 0\n\
             g = m.open_gauge()\n\
             m.reset(b)\n\
             assert b.hits() == 0 and g.drain(a) == a.hits() and m.reset_maybe(None) == 0\n\
             assert m.Counter.combined(a, a) == 101 * a.hits() and m.Gauge.measure(a) == a.hits()\n\
             assert m.Counter.combined(a, None) == 100 * a.hits()\n\
             async def later():\n    \
             assert await m.later_hits(a) == a.hits() and await m.later_maybe(None) == 0\n    \
             assert await m.later_pair(a, a) == 2 * a.hits() and await m.later_tally(t) == 1\n    \
             assert await t.later_plus(t) == 2 and await g.later_read(a) == a.hits()\n    \
             assert await f.later_plus(f) == 0 and await m.feed_later_pair(f, f, a) == a.hits()\n    \
             assert await m.Gauge.measure_later(a) == a.hits()\n    \
             await m.reset_later(a)\n    \
             assert await m.later_hits(a) == 0\n\
             asyncio.run(later())\n\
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
    compile(Language::Python, &Pyo3Backend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires Cargo PyO3 dependencies and Python"]
fn should_compile_the_python_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(Language::Python, &Pyo3Backend, Fixture::TraitBridge, None);
}

#[test]
#[ignore = "requires Cargo NAPI dependencies"]
fn should_compile_the_node_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Node, &NapiBackend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires Cargo NAPI dependencies"]
fn should_compile_the_node_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(Language::Node, &NapiBackend, Fixture::TraitBridge, None);
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_the_ruby_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Ruby, &MagnusBackend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn should_compile_the_ruby_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(Language::Ruby, &MagnusBackend, Fixture::TraitBridge, None);
}

#[test]
#[ignore = "requires R with development headers"]
fn should_compile_the_r_binding_when_functions_borrow_opaque_handles() {
    compile(Language::R, &ExtendrBackend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires R with development headers"]
fn should_compile_the_r_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(Language::R, &ExtendrBackend, Fixture::TraitBridge, None);
}

#[test]
#[ignore = "requires Cargo Rustler dependencies"]
fn should_compile_the_elixir_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Elixir, &RustlerBackend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires Cargo Rustler dependencies"]
fn should_compile_the_elixir_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(Language::Elixir, &RustlerBackend, Fixture::TraitBridge, None);
}

#[test]
#[ignore = "requires PHP with development headers"]
fn should_compile_the_php_binding_when_functions_borrow_opaque_handles() {
    compile(Language::Php, &PhpBackend, Fixture::Borrows, None);
}

#[test]
#[ignore = "requires the wasm32 target"]
fn should_compile_the_wasm_binding_when_functions_borrow_opaque_handles() {
    compile(
        Language::Wasm,
        &WasmBackend,
        Fixture::Borrows,
        Some("wasm32-unknown-unknown"),
    );
}

#[test]
#[ignore = "requires the wasm32 target"]
fn should_compile_the_wasm_binding_when_trait_bridge_functions_borrow_opaque_handles() {
    compile(
        Language::Wasm,
        &WasmBackend,
        Fixture::TraitBridge,
        Some("wasm32-unknown-unknown"),
    );
}
