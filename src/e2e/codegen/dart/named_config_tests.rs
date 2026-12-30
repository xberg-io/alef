//! A typed `json_object` argument must be passed the way the public Dart wrapper declares it.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{FunctionDef, ParamDef, TypeDef, TypeRef};
use crate::e2e::config::{ArgMapping, E2eConfig};
use crate::e2e::fixture::Fixture;

fn param(name: &str, type_name: &str) -> ParamDef {
    ParamDef {
        name: name.into(),
        ty: TypeRef::Named(type_name.into()),
        ..Default::default()
    }
}

fn dto(name: &str, has_default: bool) -> TypeDef {
    TypeDef {
        name: name.into(),
        has_default,
        has_serde: true,
        ..Default::default()
    }
}

fn call_line(params: Vec<ParamDef>, args: serde_json::Value, is_snippet: bool) -> String {
    let fixture = Fixture {
        id: "typed_argument".into(),
        description: "typed argument".into(),
        input: serde_json::json!({"document": {"title": "a"}, "config": {"limit": 1}}),
        ..Default::default()
    };
    let mut e2e = E2eConfig::default();
    e2e.call.function = "process".into();
    e2e.call.args = serde_json::from_value::<Vec<ArgMapping>>(args).unwrap();
    let functions = [FunctionDef {
        name: "process".into(),
        params,
        ..Default::default()
    }];
    // `Config` has a default, so the wrapper declares `{Config? config}`; `Document` does not.
    let type_defs = [dto("Document", false), dto("Config", true), dto("Required", false)];
    let first_class = super::values::build_dart_first_class_map(&type_defs, &[], &e2e);
    let mut rendered = String::new();
    super::test_case::render_test_case(
        &mut rendered,
        &fixture,
        super::test_case::DartTestCaseContext {
            e2e_config: &e2e,
            lang: "dart",
            bridge_class: "SampleBridge",
            dart_first_class_map: &first_class,
            adapters: &[],
            config: &ResolvedCrateConfig::default(),
            type_defs: &type_defs,
            enums: &[],
            functions: &functions,
            errors: &[],
            native_typed_dtos: is_snippet,
            is_snippet,
        },
    );
    rendered
        .lines()
        .find(|line| line.contains(".process("))
        .unwrap_or_else(|| panic!("no call in {rendered}"))
        .trim()
        .to_string()
}

fn typed(name: &str, element_type: &str) -> serde_json::Value {
    serde_json::json!({"name": name, "field": format!("input.{name}"), "type": "json_object", "element_type": element_type})
}

#[test]
fn should_name_a_defaulted_typed_config_in_tests_and_snippets() {
    for is_snippet in [false, true] {
        let line = call_line(
            vec![param("config", "Config"), param("document", "Document")],
            serde_json::json!([typed("config", "Config"), typed("document", "Document")]),
            is_snippet,
        );
        assert!(line.contains(".process(document, config: config)"), "{line}");
    }
}

#[test]
fn should_keep_typed_arguments_positional_when_the_wrapper_does() {
    for is_snippet in [false, true] {
        let line = call_line(
            vec![param("document", "Document"), param("config", "Required")],
            serde_json::json!([typed("document", "Document"), typed("config", "Required")]),
            is_snippet,
        );
        assert!(line.contains(".process(document, config)"), "{line}");
    }
}

#[test]
fn should_render_wide_unsigned_lists_as_generalized_bigint_lists() {
    let items = [serde_json::json!(9_007_199_254_740_993_u64)];
    for element in ["usize", "u64"] {
        let element = crate::e2e::codegen::scalar_element::scalar_element(element).unwrap();
        assert_eq!(
            super::values::dart_scalar_list(element, &items),
            "Uint64List.fromList([BigInt.parse('9007199254740993')])"
        );
    }
}
