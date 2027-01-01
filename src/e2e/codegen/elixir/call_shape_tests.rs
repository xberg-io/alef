//! A call's argument and result shapes follow the function it calls, not the default call.

use std::collections::{HashMap, HashSet};

use super::test_case::render_test_case;
use crate::core::config::e2e::{ArgMapping, CallOverride};
use crate::core::config::{ElixirConfig, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{FunctionDef, TypeRef};
use crate::e2e::config::{CallConfig, E2eConfig};
use crate::e2e::fixture::{Assertion, Fixture};

fn e2e_config(call: CallConfig) -> E2eConfig {
    let mut default_call = CallConfig {
        function: "extract_batch".to_string(),
        module: "Demo".to_string(),
        ..Default::default()
    };
    default_call.overrides.insert(
        "elixir".to_string(),
        CallOverride {
            keyword_args: true,
            ..Default::default()
        },
    );
    let mut config = E2eConfig {
        call: default_call,
        ..Default::default()
    };
    config.calls.insert("named".to_string(), call);
    config
}

fn render(call: CallConfig, function: FunctionDef, assertion_type: &str) -> String {
    let fixture = Fixture {
        id: "named_call".to_string(),
        call: Some("named".to_string()),
        input: if call.args.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::json!({ "query": "a" })
        },
        assertions: vec![Assertion {
            assertion_type: assertion_type.to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut out = String::new();
    render_test_case(
        &mut out,
        &fixture,
        &e2e_config(call),
        "",
        "",
        "",
        &[],
        None,
        None,
        &HashMap::new(),
        None,
        &HashSet::new(),
        &[],
        &[],
        &ResolvedCrateConfig::default(),
        &[],
        &[],
        &[function],
    );
    out
}

fn call(function: &str) -> CallConfig {
    CallConfig {
        function: function.to_string(),
        module: "Demo".to_string(),
        ..Default::default()
    }
}

#[test]
fn a_named_call_does_not_inherit_the_default_calls_keyword_form() {
    let mut named = call("score");
    named.args = vec![ArgMapping {
        name: "query".to_string(),
        field: "input.query".to_string(),
        arg_type: "json_object".to_string(),
        optional: false,
        owned: false,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }];
    let function = FunctionDef {
        name: "score".to_string(),
        ..Default::default()
    };

    let out = render(named, function, "not_error");

    assert!(out.contains("Demo.score("), "{out}");
    assert!(!out.contains("query: "), "score/1 is positional:\n{out}");
}

#[test]
fn a_fallible_function_is_matched_as_a_tagged_result_whatever_the_call_config_says() {
    let function = FunctionDef {
        name: "list_ocr_backends".to_string(),
        return_type: TypeRef::Vec(Box::new(TypeRef::String)),
        error_type: Some("DemoError".to_string()),
        ..Default::default()
    };

    let out = render(call("list_ocr_backends"), function, "not_error");

    assert!(out.contains("{:ok, result} = Demo.list_ocr_backends()"), "{out}");
}

#[test]
fn an_infallible_function_is_bound_bare_whatever_the_call_config_says() {
    let mut named = call("count");
    named.returns_result = true;
    let function = FunctionDef {
        name: "count".to_string(),
        return_type: TypeRef::Primitive(crate::core::ir::PrimitiveType::U64),
        ..Default::default()
    };

    let out = render(named, function, "not_error");

    assert!(out.contains("result = Demo.count()"), "{out}");
    assert!(!out.contains("{:ok,"), "{out}");
}

#[test]
fn a_fallible_unit_function_asserts_only_the_ok_tuple() {
    let function = FunctionDef {
        name: "clear".to_string(),
        return_type: TypeRef::Unit,
        error_type: Some("DemoError".to_string()),
        ..Default::default()
    };

    let out = render(call("clear"), function, "not_error");

    assert!(out.contains("{:ok, _result} = Demo.clear()"), "{out}");
    assert!(
        !out.contains("refute is_nil"),
        "the ok value of a unit call is nil:\n{out}"
    );
}

/// The shape of `name`, whose Rust function is fallible and whose call config claims a tagged
/// result.
fn shape_of(name: &str, config: &ResolvedCrateConfig) -> bool {
    let mut named = call(name);
    named.returns_result = true;
    let function = FunctionDef {
        name: name.to_string(),
        return_type: TypeRef::Unit,
        error_type: Some("DemoError".to_string()),
        ..Default::default()
    };
    super::call_shape::result_shape(&named, None, name, false, config, &[function]).returns_result
}

fn bridged(exclude_languages: &[&str]) -> ResolvedCrateConfig {
    ResolvedCrateConfig {
        trait_bridges: vec![TraitBridgeConfig {
            trait_name: "OcrBackend".to_string(),
            register_fn: Some("register_ocr_backend".to_string()),
            unregister_fn: Some("unregister_ocr_backend".to_string()),
            clear_fn: Some("clear_ocr_backends".to_string()),
            exclude_languages: exclude_languages.iter().map(|l| (*l).to_string()).collect(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

const LIFECYCLE: [&str; 3] = ["register_ocr_backend", "unregister_ocr_backend", "clear_ocr_backends"];

/// A bridge's NIF answers with a bare `:ok | :error`, which `{:ok, _}` does not match.
#[test]
fn a_bridge_managed_function_is_bound_bare() {
    for name in LIFECYCLE {
        assert!(!shape_of(name, &bridged(&[])), "{name}");
    }
}

#[test]
fn a_bridge_excluded_for_elixir_leaves_its_functions_to_their_signatures() {
    for excluded in ["elixir", "rustler"] {
        for name in LIFECYCLE {
            assert!(shape_of(name, &bridged(&[excluded])), "{name} with {excluded} excluded");
        }
    }
}

#[test]
fn a_function_excluded_from_elixir_keeps_the_call_configs_result_shape() {
    let config = ResolvedCrateConfig {
        elixir: Some(toml::from_str::<ElixirConfig>("exclude_functions = [\"count\"]").expect("valid config")),
        ..Default::default()
    };
    let function = FunctionDef {
        name: "count".to_string(),
        error_type: Some("DemoError".to_string()),
        ..Default::default()
    };

    let shape = super::call_shape::result_shape(&call("count"), None, "count", false, &config, &[function]);

    assert!(!shape.returns_result);
}
