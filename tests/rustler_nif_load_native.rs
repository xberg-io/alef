//! A NIF with an opaque type and a streaming adapter compiles and loads into the BEAM.

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"use futures_util::stream::{BoxStream, StreamExt};

#[derive(Debug)]
pub struct Error;

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("failure")
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct TestChunk {
    pub content: String,
}

#[derive(Clone)]
pub struct TestClient {
    prefix: String,
}

impl TestClient {
    pub fn new(prefix: String) -> Self {
        Self { prefix }
    }

    pub async fn test_stream(&self, request: String) -> Result<BoxStream<'static, Result<TestChunk, Error>>, Error> {
        let content = format!("{}{request}", self.prefix);
        Ok(futures_util::stream::iter([Ok(TestChunk { content })]).boxed())
    }
}
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn run(command: &mut Command) {
    let output = command.output().expect("spawns");
    assert!(
        output.status.success(),
        "{command:?} failed:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "requires Cargo rustler dependencies and Elixir"]
fn should_load_the_nif_of_an_opaque_type_with_a_streaming_adapter() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nfutures-util = \"0.3\"\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"elixir\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n\
         [crates.elixir]\napp_name = \"sample\"\n\
         [[crates.adapters]]\nname = \"test_stream\"\npattern = \"streaming\"\ncore_path = \"test_stream\"\n\
         owner_type = \"TestClient\"\nitem_type = \"TestChunk\"\nerror_type = \"Error\"\n\
         [[crates.adapters.params]]\nname = \"request\"\ntype = \"String\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Elixir]).expect("scaffolds");
    let bindings = RustlerBackend.generate_bindings(&api, &config).expect("generates");
    let public_api = RustlerBackend
        .generate_public_api(&api, &config)
        .expect("generates the API");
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
    let stubs: String = public_api
        .iter()
        .filter(|file| file.path.ends_with("native.ex"))
        .flat_map(|file| file.content.lines())
        .filter(|line| line.contains(":erlang.nif_error"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(stubs.contains("test_stream"), "no streaming stubs: {stubs}");
    let script = root.join("load.exs");
    write(
        &script,
        &format!(
            "defmodule Sample.Native do\n  def load(path), do: :erlang.load_nif(path, 0)\n{stubs}end\n\n\
             :ok = Sample.Native.load(~c\"{}\")\n",
            nif.join("sample").display()
        ),
    );
    run(Command::new("elixir").arg(&script));
}
