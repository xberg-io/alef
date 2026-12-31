//! A `json_object` argument with no `options_type` is typed from the IR, not passed as a string.

use super::test_file::{GoTestFileContext, render_test_file};
use crate::core::config::e2e::ArgMapping;
use crate::core::ir::{FunctionDef, ParamDef, TypeDef, TypeRef};
use crate::e2e::config::{CallConfig, E2eConfig};
use crate::e2e::fixture::Fixture;

fn render(optional: bool, options: serde_json::Value) -> String {
    render_typed(
        TypeRef::Named("Options".to_string()),
        optional,
        serde_json::json!({ "options": options }),
    )
}

fn render_typed(ty: TypeRef, optional: bool, input: serde_json::Value) -> String {
    let e2e_config = E2eConfig {
        call: CallConfig {
            function: "greet".to_string(),
            result_var: "result".to_string(),
            returns_result: true,
            result_is_simple: true,
            args: vec![ArgMapping {
                name: "options".to_string(),
                field: "input.options".to_string(),
                arg_type: "json_object".to_string(),
                optional,
                owned: false,
                element_type: None,
                go_type: None,
                vec_inner_is_ref: false,
                trait_name: None,
            }],
            ..CallConfig::default()
        },
        ..E2eConfig::default()
    };
    let fixture = Fixture {
        id: "greet_options".to_string(),
        description: "Greet with options".to_string(),
        input,
        ..Fixture::default()
    };
    let type_defs = vec![TypeDef {
        name: "Options".to_string(),
        rust_path: "covlib::Options".to_string(),
        has_serde: true,
        ..TypeDef::default()
    }];
    let functions = vec![FunctionDef {
        name: "greet".to_string(),
        rust_path: "covlib::greet".to_string(),
        params: vec![ParamDef {
            name: "options".to_string(),
            ty,
            optional,
            ..ParamDef::default()
        }],
        return_type: TypeRef::String,
        error_type: Some("GreetError".to_string()),
        ..FunctionDef::default()
    }];

    render_test_file(
        "greet",
        &[&fixture],
        GoTestFileContext {
            go_module_path: "github.com/example/covlib",
            import_alias: "pkg",
            e2e_config: &e2e_config,
            adapters: &[],
            data_enum_names: &std::collections::HashSet::new(),
            config: &crate::core::config::ResolvedCrateConfig::default(),
            type_defs: &type_defs,
            enums: &[],
            errors: &[],
            functions: &functions,
            crate_facts: None,
        },
    )
}

#[test]
fn an_optional_struct_argument_is_unmarshalled_and_passed_by_pointer() {
    let out = render(true, serde_json::json!({"shout": true}));

    assert!(out.contains("var options pkg.Options"), "{out}");
    assert!(out.contains("pkg.Greet(&options)"), "{out}");
    assert!(out.contains("\t\"encoding/json\""), "{out}");
}

#[test]
fn a_required_struct_argument_is_passed_by_value() {
    let out = render(false, serde_json::json!({"shout": true}));

    assert!(out.contains("var options pkg.Options"), "{out}");
    assert!(out.contains("pkg.Greet(options)"), "{out}");
}

#[test]
fn an_empty_object_for_an_optional_struct_argument_is_nil() {
    let out = render(true, serde_json::json!({}));

    assert!(out.contains("pkg.Greet(nil)"), "{out}");
}

#[test]
fn a_missing_list_argument_is_not_rendered_as_one_element() {
    let list = TypeRef::Vec(Box::new(TypeRef::Named("Options".to_string())));

    let out = render_typed(list, false, serde_json::json!({}));

    assert!(out.contains("pkg.Greet(nil)"), "{out}");
}
