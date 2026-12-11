//! Regression coverage for the Elixir e2e generator's options-struct rendering.
//!
//! The generator's scalar enum branch already emitted an atom, but a field declared in the
//! call's `enum_fields` whose value is a LIST fell through to the generic value renderer, which
//! emits the fixture's JSON strings. The NIF decodes a Rust `Vec<Enum>` from a list of atoms, so
//! `%ProcessConfig{features: ["structure"]}` failed with `expected Option<Vec<Feature>>` -- all
//! 41 fixtures setting `features` failed. ~keep

use super::args::{render_enum_typed_value, render_struct_fields};
use std::collections::HashMap;

fn enum_fields(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(field, ty)| ((*field).to_owned(), (*ty).to_owned()))
        .collect()
}

#[test]
fn should_render_a_declared_enum_list_field_as_atoms() {
    let object = serde_json::json!({
        "features": ["structure", "imports", "docstrings"],
        "language": "python",
    });
    let fields = enum_fields(&[("features", "Feature")]);

    let rendered = render_struct_fields(object.as_object().expect("object"), &fields, None, &[]);

    assert!(
        rendered.contains("features: [:structure, :imports, :docstrings]"),
        "a Vec<Enum> field must reach the NIF as atoms, got: {rendered}"
    );
    assert!(
        rendered.contains("language: \"python\""),
        "a non-enum field must keep its string, got: {rendered}"
    );
}

#[test]
fn should_keep_a_scalar_declared_enum_field_as_an_atom() {
    let object = serde_json::json!({ "heading_style": "atx" });
    let fields = enum_fields(&[("heading_style", "HeadingStyle")]);

    let rendered = render_struct_fields(object.as_object().expect("object"), &fields, None, &[]);

    assert_eq!(rendered, "heading_style: :atx");
}

#[test]
fn should_leave_an_undeclared_list_field_as_strings() {
    // The control: without the config entry the values are opaque strings and must not be
    // rewritten, so a consumer that never declared the field keeps what it had.
    let value = serde_json::json!(["structure", "imports"]);

    assert_eq!(render_enum_typed_value(&value, None), "[:structure, :imports]");
    let object = serde_json::json!({ "features": ["structure", "imports"] });
    let rendered = render_struct_fields(object.as_object().expect("object"), &HashMap::new(), None, &[]);
    assert!(
        rendered.contains("features: [\"structure\", \"imports\"]"),
        "an undeclared field must keep the fixture's strings, got: {rendered}"
    );
}
