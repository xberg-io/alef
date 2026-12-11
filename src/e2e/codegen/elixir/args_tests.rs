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

#[test]
fn should_render_an_ir_declared_unit_enum_field_as_an_atom_without_enum_fields_config() {
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::config::ArgMapping;
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "InputKind".to_string(),
        variants: vec![
            EnumVariant {
                name: "Bytes".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Uri".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![TypeDef {
        name: "DemoInput".to_string(),
        fields: vec![
            FieldDef {
                name: "kind".to_string(),
                ty: TypeRef::Named("InputKind".to_string()),
                ..FieldDef::default()
            },
            FieldDef {
                name: "filename".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    }];
    let args = vec![ArgMapping {
        name: "input".to_string(),
        field: "input".to_string(),
        arg_type: "json_object".to_string(),
        optional: false,
        owned: true,
        element_type: Some("DemoInput".to_string()),
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }];
    let input = serde_json::json!({ "kind": "bytes", "filename": "a.txt" });
    let fixture = Fixture {
        id: "demo".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let config = ResolvedCrateConfig::default();
    let no_enum_fields = HashMap::new();
    let no_atom_lists = std::collections::HashSet::new();

    let (setup, _args, _teardown) = super::args::build_args_and_setup(
        &input,
        &args,
        super::args::ElixirArgsContext {
            module_path: "Demo",
            options_type: None,
            options_default_fn: None,
            enum_fields: &no_enum_fields,
            fixture: &fixture,
            _handle_struct_type: None,
            _handle_atom_list_fields: &no_atom_lists,
            test_documents_path: "../../test_documents",
            adapter_request_type: None,
            enums: &enums,
            config: &config,
            type_defs: &type_defs,
            force_keyword_args: false,
        },
    );

    let joined = setup.join("\n");
    assert!(
        joined.contains("kind: :bytes"),
        "enum field must be an atom, got: {joined}"
    );
    assert!(
        joined.contains("filename: \"a.txt\""),
        "a non-enum field keeps its string, got: {joined}"
    );
}
