//! String assertions on a first-class Swift DTO's `Json` field must render JSON text.
//!
//! A type the binding renders as a Codable struct stores a bare or optional `Json` field as the
//! `JSONValue` enum (`public let data: JSONValue?`), not as a `String`. The string-assertion path
//! derived its expression from `field_is_optional` alone, so it coalesced the property to `""` and
//! emitted `(result.payload ?? "").contains("x")` — `JSONValue?` into `String?`, which Swift
//! rejects outright. That made every `contains` fixture on such a field fail to compile; the
//! same shape is latent for `equals`.
//!
//! The opaque path keeps its own behaviour: a `Json` field on a `RustBridge` typealias is a
//! `RustString` already holding JSON text, and re-encoding it would double-quote the value. The
//! negative control below pins that.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{FieldDef, FunctionDef, TypeDef, TypeRef};
use crate::e2e::config::{CallConfig, E2eConfig};
use crate::e2e::field_access::SwiftFirstClassMap;
use crate::e2e::fixture::{Assertion, Fixture};
use std::collections::HashMap;

fn json_result_ir() -> (Vec<TypeDef>, Vec<FunctionDef>) {
    let type_defs = vec![TypeDef {
        name: "ProcessResult".to_string(),
        fields: vec![
            FieldDef {
                name: "payload".to_string(),
                ty: TypeRef::Json,
                ..FieldDef::default()
            },
            FieldDef {
                name: "name".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            },
        ],
        ..TypeDef::default()
    }];
    let functions = vec![FunctionDef {
        name: "process".to_string(),
        return_type: TypeRef::Named("ProcessResult".to_string()),
        ..FunctionDef::default()
    }];
    (type_defs, functions)
}

fn fixture_with(assertion_type: &str, value: serde_json::Value) -> Fixture {
    Fixture {
        id: "payload_smoke".to_string(),
        description: "Json payload assertion".to_string(),
        call: Some("process".to_string()),
        assertions: vec![Assertion {
            assertion_type: assertion_type.to_string(),
            field: Some("payload".to_string()),
            value: Some(value),
            ..Assertion::default()
        }],
        ..Fixture::default()
    }
}

fn e2e_config() -> E2eConfig {
    let mut e2e_config = E2eConfig::default();
    e2e_config.calls.insert(
        "process".to_string(),
        CallConfig {
            function: "process".to_string(),
            result_var: "result".to_string(),
            ..CallConfig::default()
        },
    );
    e2e_config
}

fn first_class_map() -> SwiftFirstClassMap {
    SwiftFirstClassMap {
        first_class_types: ["ProcessResult".to_string()].into_iter().collect(),
        ..SwiftFirstClassMap::default()
    }
}

fn render(fixture: &Fixture, map: &SwiftFirstClassMap) -> String {
    let (type_defs, functions) = json_result_ir();
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    let mut out = String::new();
    super::test_method::render_test_method(
        &mut out,
        fixture,
        &e2e_config(),
        "process",
        "result",
        &[],
        false,
        None,
        map,
        "Sample",
        &config,
        &type_defs,
        &[],
        &functions,
        &[],
    );
    out
}

#[test]
fn contains_on_a_first_class_json_field_renders_the_leaf_json_text() {
    let out = render(
        &fixture_with("contains", serde_json::json!("JS Test Page")),
        &first_class_map(),
    );
    assert!(
        out.contains("alefJsonText(result.payload).contains(\"JS Test Page\")"),
        "a JSONValue property must be asserted through its JSON text, got:\n{out}"
    );
    assert!(
        !out.contains("(result.payload ?? \"\")"),
        "JSONValue must never be coalesced to an empty String, got:\n{out}"
    );
}

#[test]
fn equals_on_a_first_class_json_field_compares_json_text() {
    let out = render(&fixture_with("equals", serde_json::json!("done")), &first_class_map());
    assert!(
        out.contains(r#"XCTAssertEqual(alefJsonText(result.payload), "\"done\"")"#),
        "equals must compare the leaf's JSON text to the JSON spelling of the fixture value, got:\n{out}"
    );
}

#[test]
fn an_opaque_json_field_keeps_its_bridge_string_rendering() {
    // The same IR, but the binding emits `ProcessResult` as a `RustBridge` typealias: `payload`
    // is then a `RustString` of JSON text that needs no re-encoding.
    let out = render(
        &fixture_with("contains", serde_json::json!("JS Test Page")),
        &SwiftFirstClassMap::default(),
    );
    assert!(
        !out.contains("alefJsonText("),
        "an opaque JSON-bridged leaf must keep its RustString rendering, got:\n{out}"
    );
    assert!(
        out.contains("result.payload()"),
        "the opaque leaf must stay a RustString accessor, got:\n{out}"
    );
}

#[test]
fn a_json_field_reached_through_a_vec_on_a_first_class_result_is_detected() {
    let type_defs = vec![
        TypeDef {
            name: "InteractionResult".to_string(),
            fields: vec![FieldDef {
                name: "action_results".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("ActionResult".to_string()))),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
        TypeDef {
            name: "ActionResult".to_string(),
            fields: vec![FieldDef {
                name: "data".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Json)),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        },
    ];
    let functions = vec![FunctionDef {
        name: "interact".to_string(),
        return_type: TypeRef::Named("InteractionResult".to_string()),
        ..FunctionDef::default()
    }];
    // Mirrors a real consumer config: the top-level result fields are listed, which is what lets
    // the resolver strip the fixture's `interaction.` result-variable prefix.
    let mut e2e_config = E2eConfig {
        result_fields: ["action_results".to_string()].into_iter().collect(),
        ..E2eConfig::default()
    };
    e2e_config.calls.insert(
        "interact".to_string(),
        CallConfig {
            function: "interact".to_string(),
            result_var: "interaction".to_string(),
            ..CallConfig::default()
        },
    );
    let fixture = Fixture {
        id: "execute_js".to_string(),
        description: "Execute JS".to_string(),
        call: Some("interact".to_string()),
        assertions: vec![Assertion {
            assertion_type: "contains".to_string(),
            field: Some("interaction.action_results[0].data".to_string()),
            value: Some(serde_json::json!("JS Test Page")),
            ..Assertion::default()
        }],
        ..Fixture::default()
    };
    let map = SwiftFirstClassMap {
        first_class_types: ["InteractionResult".to_string(), "ActionResult".to_string()]
            .into_iter()
            .collect(),
        field_types: [
            (
                "InteractionResult".to_string(),
                [("action_results".to_string(), "ActionResult".to_string())]
                    .into_iter()
                    .collect(),
            ),
            ("ActionResult".to_string(), HashMap::new()),
        ]
        .into_iter()
        .collect(),
        ..SwiftFirstClassMap::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    let mut out = String::new();
    super::test_method::render_test_method(
        &mut out,
        &fixture,
        &e2e_config,
        "interact",
        "interaction",
        &[],
        false,
        None,
        &map,
        "Sample",
        &config,
        &type_defs,
        &[],
        &functions,
        &[],
    );
    assert!(
        out.contains("alefJsonText("),
        "nested Json leaf must render JSON text, got:\n{out}"
    );
}
