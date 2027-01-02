//! A Rustler trait bridge's lifecycle NIFs answer a failure with the core's message, not a bare atom.

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/rustler_registration_errors/core.rs");
const CONFIGURATION: &str = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.package_metadata]
authors = ["Sample Author"]
license = "MIT"

[crates.elixir]
exclude_functions = ["registry"]

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_backend"
unregister_fn = "unregister_backend"
clear_fn = "clear_backends"
registry_getter = "sample_core::registry"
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

/// Write the core crate and its Elixir binding under `root`.
fn generate(root: &Path) -> (ApiSurface, ResolvedCrateConfig, PathBuf) {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(CONFIGURATION).expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("elixir".into(), root.join("packages/elixir/native/sample_core_nif/src"));
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Elixir]).expect("scaffolds");
    let bindings = RustlerBackend.generate_bindings(&api, &config).expect("generates");
    let mut manifests = Vec::new();
    for file in scaffold.into_iter().chain(bindings) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    (api, config, manifest)
}

#[test]
fn should_declare_async_trait_for_a_bridge_with_no_async_method() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (_, _, manifest) = generate(directory.path());

    let content = std::fs::read_to_string(manifest).expect("manifest");
    assert!(content.contains("\nasync-trait = "), "{content}");
}

#[test]
#[ignore = "requires Cargo Rustler dependencies and Elixir"]
fn should_return_the_core_message_when_a_lifecycle_call_fails() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let (api, config, manifest) = generate(root);
    let target =
        std::env::var_os("ALEF_NIF_LOAD_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
    run(Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", ""));

    let library = std::fs::read_dir(target.join("debug"))
        .expect("build directory")
        .map(|entry| entry.expect("entry").path())
        .find(|path| path.extension().is_some_and(|ext| ext == "dylib" || ext == "so"))
        .expect("the NIF library");
    let nif = root.join("nif");
    std::fs::create_dir_all(&nif).expect("load directory");
    std::fs::copy(&library, nif.join("sample.so")).expect("copies the NIF");

    // The BEAM refuses a library whose NIFs the module does not declare. ~keep
    let public_api = RustlerBackend.generate_public_api(&api, &config).expect("public API");
    let native = public_api
        .iter()
        .find(|file| file.path.ends_with("native.ex"))
        .expect("native.ex");
    let module = native
        .content
        .lines()
        .find_map(|line| line.strip_prefix("defmodule "))
        .and_then(|line| line.strip_suffix(" do"))
        .expect("the NIF module");
    let stubs: String = native
        .content
        .lines()
        .filter(|line| line.contains(":erlang.nif_error"))
        .map(|line| format!("{line}\n"))
        .collect();
    let script = root.join("probe.exs");
    write(
        &script,
        &format!(
            "defmodule {module} do\n  def load(path), do: :erlang.load_nif(path, 0)\n{stubs}end\n\n\
             :ok = {module}.load(~c\"{}\")\n\
             IO.inspect({module}.register_backend(self(), \"taken\", []))\n\
             IO.inspect({module}.register_backend(self(), \"free\", []))\n\
             IO.inspect({module}.unregister_backend(\"absent\"))\n\
             IO.inspect({module}.clear_backends())\n",
            nif.join("sample").display()
        ),
    );
    assert_eq!(
        run(Command::new("elixir").arg(&script)),
        "{:error, \"plugin name is already taken\"}\n:ok\n{:error, \"no plugin named absent\"}\n:ok\n"
    );
}
