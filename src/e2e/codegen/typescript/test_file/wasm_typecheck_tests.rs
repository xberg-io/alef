//! Constructs a WASM test file must get right for `tsc`, not only for Vitest, which does not
//! type-check.

use super::snippet::references_identifier;
use super::*;
use crate::core::ir::{EnumVariant, MethodDef, ReceiverKind};
use crate::e2e::config::ArgMapping;

fn unit_enum(name: &str, variants: &[&str]) -> EnumDef {
    EnumDef {
        name: name.to_string(),
        variants: variants
            .iter()
            .map(|variant| EnumVariant {
                name: (*variant).to_string(),
                ..Default::default()
            })
            .collect(),
        serde_rename_all: Some("snake_case".to_string()),
        ..Default::default()
    }
}

fn render(
    arg: ArgMapping,
    input: serde_json::Value,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    config: &crate::core::config::ResolvedCrateConfig,
    assertion_type: &str,
) -> String {
    let mut e2e_config = E2eConfig::default();
    e2e_config.call.function = "process".to_string();
    e2e_config.call.args = vec![arg];
    let fixture = Fixture {
        id: "typecheck".to_string(),
        description: "typecheck".to_string(),
        input,
        assertions: vec![crate::e2e::fixture::Assertion {
            assertion_type: assertion_type.to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    render_test_file(
        "wasm",
        "typecheck",
        &[&fixture],
        "",
        "@sample/wasm",
        "process",
        &e2e_config.call.args.clone(),
        None,
        None,
        &e2e_config,
        type_defs,
        enums,
        &[],
        "Wasm",
        config,
        &[],
    )
}

fn arg(name: &str, arg_type: &str) -> ArgMapping {
    ArgMapping {
        name: name.to_string(),
        field: name.to_string(),
        arg_type: arg_type.to_string(),
        optional: false,
        owned: false,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

fn import_line(output: &str) -> &str {
    output
        .lines()
        .find(|line| line.starts_with("import") && line.contains("@sample/wasm"))
        .unwrap_or_else(|| panic!("generated test must import its bindings:\n{output}"))
}

#[test]
fn should_pass_a_unit_enum_argument_as_its_member() {
    let mut role = arg("role", "json_object");
    role.element_type = Some("Role".to_string());

    let output = render(
        role,
        serde_json::json!({ "role": "document" }),
        &[],
        &[unit_enum("Role", &["Query", "Document"])],
        &Default::default(),
        "not_error",
    );

    assert!(output.contains("process(WasmRole.Document)"), "got:\n{output}");
    assert!(
        references_identifier(import_line(&output), "WasmRole"),
        "got:\n{output}"
    );
}

#[test]
fn should_cast_an_undeclared_enum_value_only_where_the_fixture_expects_an_error() {
    let undeclared = |assertion_type: &str| {
        let mut role = arg("role", "json_object");
        role.element_type = Some("Role".to_string());
        let _ = crate::e2e::codegen::fixture_refusal::take();
        let output = render(
            role,
            serde_json::json!({ "role": "bogus" }),
            &[],
            &[unit_enum("Role", &["Query", "Document"])],
            &Default::default(),
            assertion_type,
        );
        (output, crate::e2e::codegen::fixture_refusal::take().len())
    };

    let (output, refusals) = undeclared("error");
    assert_eq!(refusals, 0, "got:\n{output}");
    assert!(
        output.contains("process(\"bogus\" as unknown as WasmRole)"),
        "got:\n{output}"
    );
    assert!(
        references_identifier(import_line(&output), "WasmRole"),
        "got:\n{output}"
    );

    assert_eq!(undeclared("not_error").1, 1);
}

#[test]
fn should_import_the_enums_a_trait_bridge_stub_names() {
    let mut backend = arg("backend", "test_backend");
    backend.trait_name = Some("Backend".to_string());
    let config = crate::core::config::ResolvedCrateConfig {
        trait_bridges: vec![crate::core::config::TraitBridgeConfig {
            trait_name: "Backend".into(),
            register_fn: Some("process".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let trait_type = TypeDef {
        name: "Backend".into(),
        is_trait: true,
        methods: vec![MethodDef {
            name: "stage".into(),
            return_type: TypeRef::Named("Stage".into()),
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        }],
        ..Default::default()
    };

    let output = render(
        backend,
        serde_json::Value::Null,
        &[trait_type],
        &[unit_enum("Stage", &["Early"])],
        &config,
        "not_error",
    );

    assert!(output.contains("stage(): WasmStage"), "got:\n{output}");
    assert!(
        references_identifier(import_line(&output), "WasmStage"),
        "got:\n{output}"
    );
}
