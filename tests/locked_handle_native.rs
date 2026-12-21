//! A handle with `&mut self` methods is a `std::sync::Mutex` that async calls keep locked. Compile
//! the generated Node, wasm and Ruby bindings and drive them from their hosts: a synchronous method
//! raises instead of waiting, and async calls naming the same handles in any order finish.

use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/locked_handle_native/core.rs");
/// Ruby free functions cannot take such a handle, so only Node and wasm get this one.
const MERGE: &str = include_str!("fixtures/locked_handle_native/merge.rs");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

/// Write the core crate and the scaffolded binding crate of `language`.
fn generate(root: &Path, language: Language, backend: &dyn Backend, core: &str) {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, core);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"node\", \"wasm\", \"ruby\"]\n[[crates]]\nname = \"sample-core\"\n\
         sources = [\"crates/sample-core/src/lib.rs\"]\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("ruby".into(), root.join("packages/ruby/ext/sample_core_rb/src"));
    let scaffold = alef::scaffold::scaffold(&api, &config, &[language]).expect("scaffolds");
    let bindings = backend.generate_bindings(&api, &config).expect("generates");
    for file in scaffold.into_iter().chain(bindings) {
        write(&root.join(&file.path), &file.content);
    }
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

/// Build the binding crate in `directory` as a workspace of its own and return its library.
fn build(directory: &Path, library: &str, target: Option<&str>) -> PathBuf {
    let manifest = directory.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    write(&manifest, &format!("{content}\n[workspace]\n"));
    let output = directory.join("target");
    let mut cargo = Command::new("cargo");
    cargo
        .arg("build")
        .current_dir(directory)
        .env("CARGO_TARGET_DIR", &output)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "");
    match target {
        Some(target) => {
            cargo.args(["--target", target]);
            run(&mut cargo);
            output.join(target).join("debug").join(format!("{library}.wasm"))
        }
        None => {
            run(&mut cargo);
            output.join("debug").join(format!(
                "{}{library}{}",
                std::env::consts::DLL_PREFIX,
                std::env::consts::DLL_SUFFIX
            ))
        }
    }
}

#[test]
#[ignore = "requires Cargo NAPI dependencies and Node"]
fn node_locked_handles_neither_block_the_event_loop_nor_deadlock() {
    let root = tempfile::tempdir().expect("tempdir");
    generate(root.path(), Language::Node, &NapiBackend, &format!("{CORE}{MERGE}"));
    let binding = root.path().join("crates/sample-core-node");
    write(&binding.join("build.rs"), "fn main() { napi_build::setup(); }\n");
    let manifest = binding.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("[build-dependencies]") {
        write(
            &manifest,
            &format!("{content}\n[build-dependencies]\nnapi-build = \"2\"\n"),
        );
    }
    let library = build(&binding, "sample_core_node", None);
    std::fs::copy(library, binding.join("index.node")).expect("addon");
    write(
        &binding.join("probe.cjs"),
        include_str!("fixtures/locked_handle_native/node.cjs"),
    );
    assert_eq!(run(Command::new("node").arg("probe.cjs").current_dir(&binding)), "ok\n");
}

#[test]
#[ignore = "requires the wasm32 target, the wasm-bindgen CLI and Node"]
fn wasm_locked_handles_neither_trap_nor_deadlock() {
    let root = tempfile::tempdir().expect("tempdir");
    generate(root.path(), Language::Wasm, &WasmBackend, &format!("{CORE}{MERGE}"));
    let binding = root.path().join("crates/sample-core-wasm");
    // The CLI only reads the output of the wasm-bindgen release it was built from.
    let version = run(Command::new("wasm-bindgen").arg("--version"));
    let version = version.split_whitespace().nth(1).expect("CLI version");
    let manifest = binding.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    let pinned = content.replace("wasm-bindgen = \"0.2\"", &format!("wasm-bindgen = \"={version}\""));
    assert_ne!(pinned, content, "the manifest no longer names wasm-bindgen as expected");
    write(&manifest, &pinned);
    let library = build(&binding, "sample_core_wasm", Some("wasm32-unknown-unknown"));
    run(Command::new("wasm-bindgen")
        .args(["--target", "nodejs", "--out-dir", "out"])
        .arg(library)
        .current_dir(&binding));
    // The scaffolded package is an ES module; this output is CommonJS.
    write(&binding.join("out/package.json"), "{\"type\": \"commonjs\"}\n");
    write(
        &binding.join("probe.cjs"),
        include_str!("fixtures/locked_handle_native/wasm.cjs"),
    );
    assert_eq!(run(Command::new("node").arg("probe.cjs").current_dir(&binding)), "ok\n");
}

#[test]
#[ignore = "requires Ruby with development headers"]
fn ruby_synchronous_methods_raise_while_an_async_call_holds_the_handle() {
    let root = tempfile::tempdir().expect("tempdir");
    generate(root.path(), Language::Ruby, &MagnusBackend, CORE);
    let binding = root.path().join("packages/ruby/ext/sample_core_rb/native");
    let library = build(&binding, "sample_core_rb", None);
    let extension = if cfg!(target_os = "macos") { "bundle" } else { "so" };
    std::fs::copy(library, binding.join(format!("sample_core_rb.{extension}"))).expect("extension");
    write(
        &binding.join("probe.rb"),
        include_str!("fixtures/locked_handle_native/ruby.rb"),
    );
    assert_eq!(run(Command::new("ruby").arg("probe.rb").current_dir(&binding)), "ok\n");
}

/// The tests above are ignored, so only the CI gate runs them: it must stay in the job that
/// installs their toolchains on every OS, and name each of them.
#[test]
fn ci_runs_every_ignored_test_of_this_file() {
    let workflow: serde_json::Value =
        serde_saphyr::from_str(include_str!("../.github/workflows/ci.yml")).expect("CI workflow YAML");
    let steps = workflow["jobs"]["test"]["steps"].as_array().expect("test steps");
    let gates: Vec<_> = steps
        .iter()
        .filter(|step| step["run"].as_str() == Some("mise run gate:locked-handle-native"))
        .collect();
    assert_eq!(gates.len(), 1, "the test job must run the gate exactly once");
    assert!(gates[0]["if"].is_null() && gates[0]["continue-on-error"].is_null());
    assert!(include_str!("../mise.toml").contains("python scripts/ci/run_locked_handle_gate.py"));

    let gate = include_str!("../scripts/ci/run_locked_handle_gate.py");
    let ignored: Vec<_> = include_str!("locked_handle_native.rs")
        .split("\n#[ignore")
        .skip(1)
        .map(|rest| {
            let name = rest.split_once("\nfn ").expect("an ignored test function").1;
            name.split_once('(').expect("a parameter list").0
        })
        .collect();
    assert_eq!(ignored.len(), 3, "{ignored:?}");
    for name in ignored {
        assert!(gate.contains(&format!("\"{name}\"")), "the gate does not run {name}");
    }
}
