//! #1662: a struct with carried state and core-defaulted fields encodes.

use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::process::Command;

const CORE: &str = r#"
use std::borrow::Cow;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Document {
    pub mime_type: Cow<'static, str>,
    pub size: u32,
    #[serde(skip_serializing)]
    #[cfg_attr(alef, alef(skip))]
    pub content: Vec<u8>,
}
"#;

/// Only the protocol and the functions the generated module calls; Jason itself is a Hex package.
const JASON: &str = "defprotocol Jason.Encoder do\n  def encode(value, opts)\nend\n\n\
                     defimpl Jason.Encoder, for: Map do\n  def encode(map, _opts), do: map\nend\n\n\
                     defmodule Jason do\n  def encode!(value), do: Jason.Encoder.encode(value, nil)\n\
                     \x20 def decode!(value), do: value\nend\n";

const ENCODE: &str =
    "%Sample.Document{size: 3} |> Map.put(:__alef_carried_state, \"state\") |> Jason.encode!() |> IO.inspect()";

#[test]
#[ignore = "requires Elixir"]
fn should_encode_a_struct_with_carried_state_and_core_defaults() {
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
    let module = RustlerBackend
        .generate_public_api(&api, &config)
        .expect("generates the API")
        .into_iter()
        .find(|file| file.content.contains("defmodule Sample.Document do"))
        .expect("the struct module");
    // Both steps must be present, or this exercises nothing. ~keep
    assert!(module.content.contains("Enum.reject"), "{}", module.content);
    assert!(
        module.content.contains("Map.delete(:__alef_carried_state)"),
        "{}",
        module.content
    );

    let stub = root.join("jason.ex");
    std::fs::write(&stub, JASON).expect("stub");
    let generated = root.join("document.ex");
    std::fs::write(&generated, &module.content).expect("module");
    let compiled = Command::new("elixirc")
        .arg("-o")
        .arg(root)
        .arg(&stub)
        .arg(&generated)
        .output()
        .expect("runs elixirc");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let output = Command::new("elixir")
        .arg("-pa")
        .arg(root)
        .arg("-e")
        .arg(ENCODE)
        .output()
        .expect("runs elixir");

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        module.content
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "%{size: 3}");
}
