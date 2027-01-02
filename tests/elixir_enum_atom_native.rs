//! Enum variants with acronym names: every Elixir surface spells the atom the NIF takes (#1614).

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type")]
pub enum Syntax {
    #[default]
    RDFa,
    Microdata,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Dialect {
    #[default]
    H2C,
    RDFa,
}

pub fn parse(kind: Syntax) -> Syntax {
    kind
}

pub fn parse_all(kinds: Vec<Syntax>) -> Vec<Syntax> {
    kinds
}

pub fn speak(dialect: Dialect) -> Dialect {
    dialect
}
"#;

const PROBE: &str = r#"
# The generated facade calls Jason, which this script has no dependency for.
defmodule Jason do
  def encode!(value), do: IO.iodata_to_binary(JSON.encode_to_iodata!(value))
  def decode!(value), do: JSON.decode!(value)
end

for file <- Path.wildcard(Path.join(System.argv() |> hd(), "**/*.ex")), Path.basename(file) != "native.ex" do
  Code.require_file(file)
end

# Each module function must name an atom the NIF decodes.
Sample.parse(Sample.Syntax.rdfa())
Sample.speak(Sample.Dialect.rdfa())
Sample.speak(Sample.Dialect.h2_c())
"RDFa" = Sample.Syntax.wire_value(Sample.Syntax.rdfa())
IO.inspect(Sample.parse_all([Sample.Syntax.rdfa(), :microdata]), label: "parse_all")
IO.puts("probe passed")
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
fn should_take_the_atom_of_an_acronym_variant_on_every_elixir_surface() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"elixir\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n\
         [crates.elixir]\napp_name = \"sample\"\n",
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
    for file in scaffold.into_iter().chain(bindings).chain(public_api.clone()) {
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
    let target = std::env::var_os("ALEF_ATOM_TARGET_DIR").map_or_else(|| root.join("target"), std::path::PathBuf::from);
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

    let native = public_api
        .iter()
        .find(|file| file.path.ends_with("native.ex"))
        .expect("the Native module");
    // The BEAM refuses a library whose NIFs the module does not declare. ~keep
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
            "defmodule Sample.Native do\n  def load, do: :erlang.load_nif(~c\"{}\", 0)\n{stubs}end\n\n\
             :ok = Sample.Native.load()\n{PROBE}",
            nif.join("sample").display()
        ),
    );
    let facade = public_api
        .iter()
        .find(|file| file.path.ends_with("sample.ex"))
        .expect("the facade module");
    let lib_dir = root.join(facade.path.parent().expect("lib directory"));
    run(Command::new("elixir").arg(&script).arg(lib_dir));
}
