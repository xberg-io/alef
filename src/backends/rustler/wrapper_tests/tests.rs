use crate::backends::rustler::RustlerBackend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

/// The part of Jason the generated encoders and tests use, for a project with no dependencies.
const JASON: &str = r#"
defprotocol Jason.Encoder do
  @fallback_to_any true
  def encode(value, opts)
end

defimpl Jason.Encoder, for: Any do
  def encode(value, _opts), do: value
end

defmodule Jason do
  # A string is quoted, so that a field holding JSON text has to hold valid JSON.
  def encode!(value) when is_binary(value), do: "\"" <> value <> "\""
  def encode!(value), do: deep(value)
  def decode!("\"" <> text), do: String.trim_trailing(text, "\"")
  def decode!(value) when is_binary(value), do: raise(ArgumentError, "not JSON: #{value}")
  def decode!(value), do: value

  defp deep(%_{} = struct), do: struct |> Jason.Encoder.encode([]) |> deep()
  defp deep(map) when is_map(map), do: Map.new(map, fn {key, value} -> {to_string(key), deep(value)} end)
  defp deep(list) when is_list(list), do: Enum.map(list, &deep/1)
  defp deep(value), do: value
end
"#;

#[test]
fn generated_elixir_tests_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config(
        "elixir",
        "[[crates.trait_bridges]]\ntrait_name = \"Walker\"\nparam_name = \"visitor\"\nresult_type = \"Color\"\n",
    );
    let mut surface = dynamic_wrappers::surface();
    // A function that takes a visitor directly, which the facade runs through a receive loop.
    let mut walk = surface
        .functions
        .iter()
        .find(|f| f.name == "build")
        .expect("build")
        .clone();
    walk.name = "walk".to_string();
    walk.params.truncate(2);
    walk.params[1].name = "visitor".to_string();
    surface.functions.push(walk);
    let mut files = RustlerBackend.generate_public_api(&surface, &config).expect("generate");
    // `Jason.Encoder` has to be defined before the structs that implement it are compiled.
    let Some(elixir) = toolchain::ELIXIR_SCRIPT.open() else {
        return;
    };
    for file in &mut files {
        if file.path.ends_with("wrappers_test.exs") {
            file.content = format!("Code.require_file(\"jason.exs\", __DIR__)\n{}", file.content);
        }
    }
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("packages/elixir");
    std::fs::write(project.join("alef_wrappers/jason.exs"), JASON).expect("write Jason stand-in");
    let facade = project.join("lib/demo.ex");
    let shape = project.join("lib/demo/shape.ex");
    let color = project.join("lib/demo/color.ex");
    dynamic_wrappers::assert_suite_catches(
        &elixir,
        &["alef_wrappers/wrappers_test.exs"],
        &project,
        &[
            (&facade, "Demo.Native.fetch_async(url)", "Demo.Native.fetch_async(\"\")"),
            (
                &facade,
                "Demo.Native.render(options)",
                "Demo.Native.build(options, nil, nil)",
            ),
            (
                &facade,
                "Demo.Native.session_push(obj, values, flag)",
                "Demo.Native.session_push(obj, values, false)",
            ),
            (&color, "do: \"sky_blue\"", "do: \"deep_red\""),
            (&facade, "v -> Jason.encode!(Enum.map(v, &encode_shape/1))", "_ -> nil"),
            (&shape, "__alef_wire_payload(payload, %{}, %{})", "%{}"),
        ],
    );
}
