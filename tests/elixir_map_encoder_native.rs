//! #1460: the generated `Jason.Encoder` of a struct holding a map compiles without warnings.

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::process::Command;

const CORE: &str = r#"
use std::collections::HashMap;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Policy {
    Keep,
    Limit { max: u32 },
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub policies: HashMap<String, Policy>,
    pub nested: HashMap<String, HashMap<String, Policy>>,
}
"#;

/// Only the protocol and the two functions the generated modules call; Jason itself is a Hex package.
const JASON: &str = "defprotocol Jason.Encoder do\n  def encode(value, opts)\nend\n\n\
                     defmodule Jason do\n  def encode!(value), do: value\n  def decode!(value), do: value\nend\n";

#[test]
#[ignore = "requires Elixir"]
fn should_compile_a_map_encoder_with_warnings_as_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("lib.rs");
    std::fs::write(&source, CORE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages = [\"elixir\"]\n[[crates]]\nname = \"sample\"\nsources = []\n\
         [crates.elixir]\napp_name = \"sample\"\n",
    )
    .expect("configuration")
    .resolve()
    .expect("resolves")
    .remove(0);

    let stub = root.join("jason.ex");
    std::fs::write(&stub, JASON).expect("stub");
    let mut command = Command::new("elixirc");
    command.arg("--warnings-as-errors").arg("-o").arg(root).arg(&stub);
    let mut encoders = 0;
    for (index, file) in RustlerBackend
        .generate_public_api(&api, &config)
        .expect("generates the API")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|ext| ext == "ex"))
        .filter(|file| file.content.contains("Jason.Encoder") || file.content.contains("def to_json("))
        .enumerate()
    {
        encoders += file.content.matches("Map.new(").count();
        let path = root.join(format!("module_{index}.ex"));
        std::fs::write(&path, &file.content).expect("module");
        command.arg(path);
    }
    assert!(encoders > 0, "no generated module encodes a map");
    let output = command.output().expect("runs elixirc");
    let diagnostics = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // `elixirc` 1.20 exits 0 on this warning despite the flag, so the output decides. ~keep
    assert!(
        output.status.success() && !diagnostics.contains("warning:"),
        "{diagnostics}"
    );
}
