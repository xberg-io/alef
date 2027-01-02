//! Regression coverage for the Elixir e2e generator's options-struct rendering.
//!
//! The generator's scalar enum branch already emitted an atom, but a field declared in the
//! call's `enum_fields` whose value is a LIST fell through to the generic value renderer, which
//! emits the fixture's JSON strings. The NIF decodes a Rust `Vec<Enum>` from a list of atoms, so
//! `%ProcessConfig{features: ["structure"]}` failed with `expected Option<Vec<Feature>>` -- all
//! 41 fixtures setting `features` failed. ~keep

use super::args::{TypedRenderContext, render_enum_typed_value, render_typed_struct_fields};
use std::collections::HashMap;

fn enum_fields(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(field, ty)| ((*field).to_owned(), (*ty).to_owned()))
        .collect()
}

fn render_fields(object: &serde_json::Value, fields: &HashMap<String, String>) -> String {
    let render = TypedRenderContext {
        module_path: "Demo",
        enums: &[],
        type_defs: &[],
        configured_enum_fields: fields,
        mock_base_var: None,
        docs_files: &[],
    };
    render_typed_struct_fields(object.as_object().expect("object"), "FixtureInput", fields, render)
}

#[test]
fn should_render_a_declared_enum_list_field_as_atoms() {
    let object = serde_json::json!({
        "features": ["structure", "imports", "docstrings"],
        "language": "python",
    });
    let fields = enum_fields(&[("features", "Feature")]);

    let rendered = render_fields(&object, &fields);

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

    let rendered = render_fields(&object, &fields);

    assert_eq!(rendered, "heading_style: :atx");
}

#[test]
fn should_leave_an_undeclared_list_field_as_strings() {
    // The control: without the config entry the values are opaque strings and must not be
    // rewritten, so a consumer that never declared the field keeps what it had.
    let value = serde_json::json!(["structure", "imports"]);

    assert_eq!(render_enum_typed_value(&value, None, None), "[:structure, :imports]");
    let object = serde_json::json!({ "features": ["structure", "imports"] });
    let rendered = render_fields(&object, &HashMap::new());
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
            facade: None,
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

#[test]
fn should_render_nested_dto_and_flat_enum_fields_as_decodable_literals() {
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::config::ArgMapping;
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "OutputFormat".to_string(),
        serde_rename_all: Some("lowercase".to_string()),
        variants: vec![
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![
        TypeDef {
            name: "ExtractInput".to_string(),
            fields: vec![
                FieldDef {
                    name: "kind".to_string(),
                    ty: TypeRef::Named("InputKind".to_string()),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "config".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("FileExtractionConfig".to_string()))),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        },
        TypeDef {
            name: "FileExtractionConfig".to_string(),
            fields: vec![
                FieldDef {
                    name: "output_format".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("OutputFormat".to_string()))),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "force_ocr".to_string(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        },
    ];
    let args = vec![ArgMapping {
        name: "input".to_string(),
        field: "input".to_string(),
        arg_type: "json_object".to_string(),
        optional: false,
        owned: true,
        element_type: Some("ExtractInput".to_string()),
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }];
    let input = serde_json::json!({
        "kind": "bytes",
        "config": {"output_format": "markdown", "force_ocr": true}
    });
    let fixture = Fixture {
        id: "nested_dto".to_string(),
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
            facade: None,
        },
    );

    let joined = setup.join("\n");
    assert!(
        joined.contains("config: %Demo.FileExtractionConfig{"),
        "nested DTO field must render as a typed struct, got: {joined}"
    );
    assert!(
        joined.contains("output_format: %{__struct__: Demo.OutputFormat, type: \"markdown\", custom: nil}"),
        "a flat NifStruct enum field must carry its discriminator and payload keys, got: {joined}"
    );
    assert!(
        joined.contains("force_ocr: true"),
        "nested scalar fields must keep their value, got: {joined}"
    );
}

#[test]
fn should_keep_top_level_config_out_of_the_whole_input_struct() {
    use crate::core::config::ResolvedCrateConfig;
    use crate::core::ir::FieldDef;
    use crate::e2e::config::ArgMapping;
    use crate::e2e::fixture::Fixture;

    let type_defs = vec![
        crate::core::ir::TypeDef {
            name: "ExtractInput".to_string(),
            fields: vec![FieldDef {
                name: "kind".to_string(),
                ty: crate::core::ir::TypeRef::String,
                ..FieldDef::default()
            }],
            ..Default::default()
        },
        crate::core::ir::TypeDef {
            name: "FileExtractionConfig".to_string(),
            fields: vec![FieldDef {
                name: "output_format".to_string(),
                ty: crate::core::ir::TypeRef::String,
                ..FieldDef::default()
            }],
            ..Default::default()
        },
    ];
    let args = vec![
        ArgMapping {
            name: "input".to_string(),
            field: "input".to_string(),
            arg_type: "json_object".to_string(),
            optional: false,
            owned: true,
            element_type: Some("ExtractInput".to_string()),
            go_type: None,
            vec_inner_is_ref: false,
            trait_name: None,
        },
        ArgMapping {
            name: "config".to_string(),
            field: "config".to_string(),
            arg_type: "json_object".to_string(),
            optional: true,
            owned: true,
            element_type: Some("FileExtractionConfig".to_string()),
            go_type: None,
            vec_inner_is_ref: false,
            trait_name: None,
        },
    ];
    let input = serde_json::json!({"kind": "bytes"});
    let fixture = Fixture {
        id: "top_level_config".to_string(),
        input: input.clone(),
        config: Some(serde_json::json!({"output_format": "markdown"})),
        ..Fixture::default()
    };
    let config = ResolvedCrateConfig::default();
    let no_enum_fields = HashMap::new();
    let no_atom_lists = std::collections::HashSet::new();

    let (setup, call_args, _teardown) = super::args::build_args_and_setup(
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
            enums: &[],
            config: &config,
            type_defs: &type_defs,
            force_keyword_args: false,
            facade: None,
        },
    );

    let joined = setup.join("\n");
    assert!(
        !joined.contains("ExtractInput{config:"),
        "whole-input struct must not contain the fixture-level config, got: {joined}"
    );
    assert!(
        joined.contains("config_value = %Demo.FileExtractionConfig{output_format: \"markdown\"}"),
        "config arg must still receive the fixture-level config, got: {joined}"
    );
    assert!(
        call_args.contains("input_value") && call_args.contains("config_value"),
        "both args must reach the call, got: {call_args}"
    );
}

struct ArgsRun<'a> {
    input: &'a serde_json::Value,
    fixture: &'a crate::e2e::fixture::Fixture,
    args: &'a [crate::e2e::config::ArgMapping],
    enums: &'a [crate::core::ir::EnumDef],
    type_defs: &'a [crate::core::ir::TypeDef],
    options_type: Option<&'a str>,
    options_default_fn: Option<&'a str>,
}

fn run_args(run: ArgsRun<'_>) -> (Vec<String>, String) {
    let config = crate::core::config::ResolvedCrateConfig::default();
    let no_enum_fields = HashMap::new();
    let no_atom_lists = std::collections::HashSet::new();
    let (setup, call_args, _teardown) = super::args::build_args_and_setup(
        run.input,
        run.args,
        super::args::ElixirArgsContext {
            module_path: "Demo",
            options_type: run.options_type,
            options_default_fn: run.options_default_fn,
            enum_fields: &no_enum_fields,
            fixture: run.fixture,
            _handle_struct_type: None,
            _handle_atom_list_fields: &no_atom_lists,
            test_documents_path: "../../test_documents",
            adapter_request_type: None,
            enums: run.enums,
            config: &config,
            type_defs: run.type_defs,
            force_keyword_args: false,
            facade: None,
        },
    );
    (setup, call_args)
}

fn json_object_arg(name: &str, field: &str, element_type: &str) -> crate::e2e::config::ArgMapping {
    crate::e2e::config::ArgMapping {
        name: name.to_string(),
        field: field.to_string(),
        arg_type: "json_object".to_string(),
        optional: false,
        owned: true,
        element_type: Some(element_type.to_string()),
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

#[test]
fn should_render_serde_renamed_struct_field_under_its_rust_key() {
    use crate::core::ir::{FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let type_defs = vec![TypeDef {
        name: "DemoInput".to_string(),
        fields: vec![
            FieldDef {
                name: "output_format".to_string(),
                ty: TypeRef::String,
                serde_rename: Some("format".to_string()),
                ..FieldDef::default()
            },
            FieldDef {
                name: "hidden".to_string(),
                ty: TypeRef::String,
                binding_excluded: true,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    }];
    let input = serde_json::json!({"format": "markdown", "hidden": "secret"});
    let fixture = Fixture {
        id: "renamed".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &[],
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains("output_format: \"markdown\""),
        "a serde-renamed field must be emitted under its Rust field name, got: {joined}"
    );
    assert!(
        !joined.contains("DemoInput{format: \"markdown\""),
        "the serde wire key must not leak into the Elixir struct literal, got: {joined}"
    );
    assert!(
        !joined.contains("hidden:"),
        "binding-excluded fields are absent from the NifStruct and must be skipped, got: {joined}"
    );
}

#[test]
fn should_resolve_serde_renamed_field_through_options_default_fn() {
    use crate::core::ir::{FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let type_defs = vec![TypeDef {
        name: "DemoOptions".to_string(),
        fields: vec![FieldDef {
            name: "max_items".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
            serde_rename: Some("maxItems".to_string()),
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    }];
    let input = serde_json::json!({"maxItems": 3});
    let fixture = Fixture {
        id: "default_options".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("options", "input", "DemoOptions")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &[],
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: Some("default_options"),
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains("options_value = %{options_value | max_items: 3}"),
        "the struct-update path must also map serde wire keys back to Rust field names, got: {joined}"
    );
}

#[test]
fn should_render_renamed_unit_enum_variants_as_the_rust_variant_atom() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "Mode".to_string(),
        variants: vec![
            EnumVariant {
                name: "Foo".to_string(),
                serde_rename: Some("custom-name".to_string()),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Bar".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![TypeDef {
        name: "DemoInput".to_string(),
        fields: vec![
            FieldDef {
                name: "mode".to_string(),
                ty: TypeRef::Named("Mode".to_string()),
                ..FieldDef::default()
            },
            FieldDef {
                name: "modes".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("Mode".to_string()))),
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    }];
    let input = serde_json::json!({
        "mode": "custom-name",
        "modes": ["custom-name", "Bar"]
    });
    let fixture = Fixture {
        id: "renamed_enum".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains("mode: :foo"),
        "a serde-renamed unit variant must resolve back to its Rust variant atom, got: {joined}"
    );
    assert!(
        joined.contains("modes: [:foo, :bar]"),
        "each list element must resolve to the declared variant atom too, got: {joined}"
    );
    assert!(
        !joined.contains("custom_name"),
        "the wire string's snake_case must not become the atom, got: {joined}"
    );
}

#[test]
fn should_render_untagged_flat_data_enum_payload_against_its_variant_field_type() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "FileFormat".to_string(),
        serde_untagged: true,
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::Named("CustomFormat".to_string()),
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![
        TypeDef {
            name: "DemoInput".to_string(),
            fields: vec![FieldDef {
                name: "format".to_string(),
                ty: TypeRef::Named("FileFormat".to_string()),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
        TypeDef {
            name: "CustomFormat".to_string(),
            fields: vec![FieldDef {
                name: "format".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
    ];
    let input = serde_json::json!({"format": {"format": "markdown"}});
    let fixture = Fixture {
        id: "untagged_enum".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains(
            "format: %{__struct__: Demo.FileFormat, type: \"Text\", text: %Demo.CustomFormat{format: \"markdown\"}}"
        ),
        "an untagged payload must resolve to its matching variant and typed payload struct, got: {joined}"
    );
    assert!(
        crate::e2e::codegen::fixture_refusal::take_error("elixir").is_none(),
        "a resolvable untagged payload must not record a refusal"
    );
}

#[test]
fn should_render_internally_tagged_merged_payload_as_a_typed_struct() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "RenderedFormat".to_string(),
        serde_tag: Some("kind".to_string()),
        variants: vec![
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::Named("CustomFormat".to_string()),
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![
        TypeDef {
            name: "DemoInput".to_string(),
            fields: vec![FieldDef {
                name: "format".to_string(),
                ty: TypeRef::Named("RenderedFormat".to_string()),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
        TypeDef {
            name: "CustomFormat".to_string(),
            fields: vec![FieldDef {
                name: "format".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
    ];
    let input = serde_json::json!({"format": {"kind": "Custom", "format": "pdf"}});
    let fixture = Fixture {
        id: "merged_payload".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains(
            "format: %{__struct__: Demo.RenderedFormat, kind: \"Custom\", custom: %Demo.CustomFormat{format: \"pdf\"}}"
        ),
        "an internally tagged flattened payload must render as a typed struct, got: {joined}"
    );
}

#[test]
fn should_refuse_an_internally_tagged_non_flattened_payload_instead_of_emitting_a_plain_map() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let _ = crate::e2e::codegen::fixture_refusal::take();
    let enums = vec![EnumDef {
        name: "RawFormat".to_string(),
        serde_tag: Some("kind".to_string()),
        variants: vec![
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Data".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![TypeDef {
        name: "DemoInput".to_string(),
        fields: vec![FieldDef {
            name: "format".to_string(),
            ty: TypeRef::Named("RawFormat".to_string()),
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    }];
    let input = serde_json::json!({"format": {"kind": "Data"}});
    let fixture = Fixture {
        id: "non_flattened".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains("raise \"alef: fixture value for flat data enum `RawFormat`"),
        "an unsupported flat enum payload must not silently render as a plain map, got: {joined}"
    );
    assert!(
        !joined.contains("%{kind: \"Data\"}"),
        "the fallback plain string-keyed map must be gone, got: {joined}"
    );
    let error = crate::e2e::codegen::fixture_refusal::take_error("elixir")
        .expect("an unsupported flat enum payload must record a generation refusal");
    let message = format!("{error:#}");
    assert!(
        message.contains("RawFormat") && message.contains("cannot be resolved"),
        "the refusal must name the enum and reason, got: {message}"
    );
}

#[test]
fn should_resolve_container_rename_all_wire_keys_for_typed_fields() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "OutputFormat".to_string(),
        serde_rename_all: Some("lowercase".to_string()),
        variants: vec![
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![
        TypeDef {
            name: "ExtractInput".to_string(),
            serde_rename_all: Some("kebab-case".to_string()),
            fields: vec![
                FieldDef {
                    name: "kind".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "extraction_config".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("FileExtractionConfig".to_string()))),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        },
        TypeDef {
            name: "FileExtractionConfig".to_string(),
            serde_rename_all: Some("kebab-case".to_string()),
            fields: vec![
                FieldDef {
                    name: "output_format".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("OutputFormat".to_string()))),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "force_ocr".to_string(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        },
    ];
    let input = serde_json::json!({
        "kind": "bytes",
        "extraction-config": {"output-format": "markdown", "force-ocr": true}
    });
    let fixture = Fixture {
        id: "container_rename_all".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "ExtractInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains("extraction_config: %Demo.FileExtractionConfig{"),
        "a container rename_all wire key must resolve to its nested typed struct, got: {joined}"
    );
    assert!(
        joined.contains("output_format: %{__struct__: Demo.OutputFormat, type: \"markdown\", custom: nil}"),
        "a renamed enum field must still render as a typed literal, got: {joined}"
    );
    assert!(
        joined.contains("force_ocr: true"),
        "nested scalar fields must keep their value, got: {joined}"
    );
}

#[test]
fn should_match_untagged_flat_data_enum_payload_with_container_rename_all() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    let enums = vec![EnumDef {
        name: "FileFormat".to_string(),
        serde_untagged: true,
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::Named("CustomFormat".to_string()),
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Markdown".to_string(),
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }];
    let type_defs = vec![
        TypeDef {
            name: "DemoInput".to_string(),
            fields: vec![FieldDef {
                name: "format".to_string(),
                ty: TypeRef::Named("FileFormat".to_string()),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
        TypeDef {
            name: "CustomFormat".to_string(),
            serde_rename_all: Some("kebab-case".to_string()),
            fields: vec![FieldDef {
                name: "output_format".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
    ];
    let input = serde_json::json!({"format": {"output-format": "markdown"}});
    let fixture = Fixture {
        id: "untagged_container_rename_all".to_string(),
        input: input.clone(),
        ..Fixture::default()
    };
    let args = [json_object_arg("input", "input", "DemoInput")];

    let (setup, _) = run_args(ArgsRun {
        input: &input,
        fixture: &fixture,
        args: &args,
        enums: &enums,
        type_defs: &type_defs,
        options_type: None,
        options_default_fn: None,
    });

    let joined = setup.join("\n");
    assert!(
        joined.contains(
            "format: %{__struct__: Demo.FileFormat, type: \"Text\", text: %Demo.CustomFormat{output_format: \"markdown\"}}"
        ),
        "an untagged payload keyed by a container rename_all wire name must match its variant, got: {joined}"
    );
    assert!(
        crate::e2e::codegen::fixture_refusal::take_error("elixir").is_none(),
        "a resolvable untagged payload must not record a refusal"
    );
}

/// A data enum's unit variant reaches the configured-enum renderer as its wire name.
#[test]
fn should_render_the_variant_atom_for_the_wire_name_of_a_data_enum() {
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};
    let enum_def = EnumDef {
        name: "Syntax".to_string(),
        serde_rename_all: Some("lowercase".to_string()),
        variants: vec![
            EnumVariant {
                name: "RDFa".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                fields: vec![FieldDef {
                    name: "name".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let fields = enum_fields(&[("syntax", "Syntax"), ("syntaxes", "Syntax")]);
    let render = TypedRenderContext {
        module_path: "Demo",
        enums: std::slice::from_ref(&enum_def),
        type_defs: &[],
        configured_enum_fields: &fields,
        mock_base_var: None,
        docs_files: &[],
    };
    let object = serde_json::json!({ "syntax": "rdfa", "syntaxes": ["rdfa"] });

    let rendered = render_typed_struct_fields(object.as_object().expect("object"), "FixtureInput", &fields, render);

    assert!(rendered.contains("syntax: :rd_fa"), "{rendered}");
    assert!(rendered.contains("syntaxes: [:rd_fa]"), "{rendered}");
}
