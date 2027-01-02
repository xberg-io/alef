//! A generated call has the shape of the facade function it calls.

use super::ElixirCodegen;
use crate::core::ir::{EnumDef, EnumVariant, FunctionDef, ParamDef, TypeDef, TypeRef};
use serde_json::json;

const CONFIG: &str = r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "Sample"
args = [{ name = "input", field = "input.input", type = "string" }]

[crates.e2e.call.overrides.elixir]
keyword_args = true

[crates.e2e.calls.extract_batch]
function = "extract_batch"
module = "Sample"
args = [
  { name = "inputs", field = "input.inputs", type = "json_object" },
  { name = "config", field = "input.config", type = "json_object" },
]

[crates.e2e.calls.configured]
function = "extract_batch"
module = "Sample"
args = [
  { name = "inputs", field = "input.inputs", type = "json_object", element_type = "String", optional = true },
  { name = "config", field = "input.config", type = "json_object", optional = true },
]

[crates.e2e.calls.configured.overrides.elixir]
options_type = "Config"
options_via = "default_config"

[crates.e2e.calls.embed_all]
function = "embed_all"
module = "Sample"
args = [
  { name = "text", field = "input.text", type = "string" },
  { name = "roles", field = "input.roles", type = "json_object" },
]

[crates.e2e.calls.embed_listed]
function = "embed_all"
module = "Sample"
args = [
  { name = "text", field = "input.text", type = "string" },
  { name = "roles", field = "input.roles", type = "json_object", element_type = "Role" },
]

[crates.e2e.calls.route_all]
function = "route_all"
module = "Sample"
args = [
  { name = "text", field = "input.text", type = "string" },
  { name = "modes", field = "input.modes", type = "json_object" },
]

[crates.e2e.calls.route]
function = "route"
module = "Sample"
args = [
  { name = "text", field = "input.text", type = "string" },
  { name = "mode", field = "input.mode", type = "json_object", element_type = "Mode" },
]

[crates.e2e.calls.embed]
function = "embed"
module = "Sample"
args = [
  { name = "text", field = "input.text", type = "string" },
  { name = "role", field = "input.role", type = "json_object", element_type = "Role" },
]
"#;

fn param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn function(name: &str, params: Vec<ParamDef>) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        params,
        return_type: TypeRef::String,
        ..Default::default()
    }
}

fn generate(fixture: serde_json::Value) -> String {
    let functions = [
        function(
            "route_all",
            vec![
                param("text", TypeRef::String, false),
                param(
                    "modes",
                    TypeRef::Vec(Box::new(TypeRef::Named("Mode".to_string()))),
                    false,
                ),
            ],
        ),
        function(
            "route",
            vec![
                param("text", TypeRef::String, false),
                param("mode", TypeRef::Named("Mode".to_string()), false),
            ],
        ),
        function(
            "embed_all",
            vec![
                param("text", TypeRef::String, false),
                param(
                    "roles",
                    TypeRef::Vec(Box::new(TypeRef::Named("Role".to_string()))),
                    false,
                ),
            ],
        ),
        function(
            "extract_batch",
            vec![
                param("inputs", TypeRef::Vec(Box::new(TypeRef::String)), true),
                param("config", TypeRef::String, true),
            ],
        ),
        function(
            "embed",
            vec![
                param("text", TypeRef::String, false),
                param("role", TypeRef::Named("Role".to_string()), false),
            ],
        ),
    ];
    let types: [TypeDef; 0] = [];
    let role = EnumDef {
        name: "Role".to_string(),
        variants: ["Query", "Document"]
            .map(|name| EnumVariant {
                name: name.to_string(),
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    // The same variants, internally tagged.
    let mode = EnumDef {
        name: "Mode".to_string(),
        serde_tag: Some("type".to_string()),
        ..role.clone()
    };
    crate::e2e::codegen::test_support::generate_files_with_enums(
        &ElixirCodegen,
        CONFIG,
        &[fixture],
        &types,
        &functions,
        &[role, mode],
    )
    .into_iter()
    .filter(|file| file.path.to_string_lossy().ends_with("_test.exs"))
    .map(|file| file.content)
    .collect()
}

#[test]
fn a_function_with_two_trailing_optional_parameters_is_called_with_keywords() {
    let test = generate(json!({ "id": "batch", "description": "batch", "call": "extract_batch",
        "input": { "inputs": ["a"] }, "assertions": [{ "type": "not_error" }] }));

    assert!(test.contains("Sample.extract_batch(inputs: "), "{test}");
}

#[test]
fn a_unit_enum_argument_is_an_atom() {
    let test = generate(json!({ "id": "embeds", "description": "embed", "call": "embed",
        "input": { "text": "a", "role": "document" }, "assertions": [{ "type": "not_error" }] }));

    assert!(test.contains("Sample.embed(\"a\", :document)"), "{test}");
}

#[test]
fn a_keyword_argument_is_named_when_the_ones_before_it_are_absent() {
    let test = generate(json!({ "id": "batch", "description": "batch", "call": "extract_batch",
        "input": { "config": { "a": 1 } }, "assertions": [{ "type": "not_error" }] }));

    assert!(test.contains("Sample.extract_batch(inputs: nil, config: "), "{test}");
}

#[test]
fn a_keyword_argument_is_named_once() {
    let test = generate(
        json!({ "id": "configured", "description": "configured", "call": "configured",
        "input": { "inputs": ["a"], "config": { "a": 1 } }, "assertions": [{ "type": "not_error" }] }),
    );

    assert!(
        test.contains("Sample.extract_batch(inputs: [\"a\"], config: config_value)"),
        "{test}"
    );
}

/// The facade encodes a list of enums with `Jason.encode!`, and the core reads its serde names.
#[test]
fn a_list_of_unit_enums_stays_a_list_of_wire_names() {
    for call in ["embed_all", "embed_listed"] {
        let test = generate(json!({ "id": "embeds", "description": "embed", "call": call,
            "input": { "text": "a", "roles": ["query", "document"] }, "assertions": [{ "type": "not_error" }] }));

        assert!(
            test.contains("Sample.embed_all(\"a\", [\"query\", \"document\"])"),
            "{call}: {test}"
        );
    }

    // A tagged enum goes through the facade's `encode_mode/1`, which takes atoms and no strings.
    let test = generate(json!({ "id": "routes", "description": "route", "call": "route_all",
        "input": { "text": "a", "modes": ["query", "document"] }, "assertions": [{ "type": "not_error" }] }));
    assert!(test.contains("Sample.route_all(\"a\", [:query, :document])"), "{test}");
}

/// A scalar tagged enum reaches the NIF's own decoder, which takes the atom.
#[test]
fn a_tagged_unit_enum_argument_is_an_atom() {
    let test = generate(json!({ "id": "routes", "description": "route", "call": "route",
        "input": { "text": "a", "mode": "document" }, "assertions": [{ "type": "not_error" }] }));

    assert!(test.contains("Sample.route(\"a\", :document)"), "{test}");
}

/// `{"type":"Document"}` is the serde wire form of a unit variant of an internally tagged enum.
#[test]
fn the_object_form_of_a_tagged_unit_enum_is_an_atom() {
    let test = generate(json!({ "id": "routes", "description": "route", "call": "route",
        "input": { "text": "a", "mode": { "type": "Document" } }, "assertions": [{ "type": "not_error" }] }));
    assert!(test.contains("Sample.route(\"a\", :document)"), "{test}");

    let test = generate(json!({ "id": "routes", "description": "route", "call": "route_all",
        "input": { "text": "a", "modes": [{ "type": "Query" }, "document"] },
        "assertions": [{ "type": "not_error" }] }));
    assert!(test.contains("Sample.route_all(\"a\", [:query, :document])"), "{test}");
}
