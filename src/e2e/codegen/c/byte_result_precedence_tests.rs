//! Which of the core signature and `result_is_bytes` decides that a call returns a byte buffer.

use super::*;
use crate::core::ir::{FunctionDef, MethodDef, TypeDef, TypeRef};

fn byte_call(name: &str, declared_bytes: bool) -> CallConfig {
    CallConfig {
        function: name.into(),
        result_is_bytes: declared_bytes,
        ..CallConfig::default()
    }
}

fn function(name: &str, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.into(),
        return_type,
        ..FunctionDef::default()
    }
}

fn client(method: &str, return_type: TypeRef) -> TypeDef {
    TypeDef {
        name: "Client".into(),
        methods: vec![MethodDef {
            name: method.into(),
            return_type,
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }
}

#[test]
fn a_resolved_signature_overrides_a_stale_bytes_declaration() {
    let functions = [function("render", TypeRef::String)];
    let ir = CallIr {
        functions: &functions,
        type_defs: &[],
    };

    assert!(!resolve_call_info(&byte_call("render", true), "c", ir, None).result_is_bytes);
}

#[test]
fn an_unresolved_call_falls_back_to_the_declaration() {
    let functions = [function("render", TypeRef::String)];
    let ir = CallIr {
        functions: &functions,
        type_defs: &[],
    };

    assert!(resolve_call_info(&byte_call("speech", true), "c", ir, None).result_is_bytes);
    assert!(!resolve_call_info(&byte_call("speech", false), "c", ir, None).result_is_bytes);
}

#[test]
fn a_client_call_reads_its_method_not_the_free_function_of_the_same_name() {
    let functions = [function("speech", TypeRef::String)];
    let type_defs = [client("speech", TypeRef::Optional(Box::new(TypeRef::Bytes)))];
    let ir = CallIr {
        functions: &functions,
        type_defs: &type_defs,
    };
    let mut e2e = E2eConfig {
        call: byte_call("speech", false),
        ..E2eConfig::default()
    };
    e2e.call.overrides.insert(
        "c".into(),
        crate::core::config::e2e::CallOverride {
            client_factory: Some("create_client".into()),
            ..Default::default()
        },
    );

    let info = resolve_fixture_call_info(&Fixture::default(), &e2e, &ResolvedCrateConfig::default(), "c", ir);

    assert!(info.result_is_bytes);
    assert!(info.result_is_option);
    assert!(info.result_type_name.require().is_ok());
}

#[test]
fn a_client_method_that_is_not_optional_ignores_an_optional_free_function_of_the_same_name() {
    let functions = [function("speech", TypeRef::Optional(Box::new(TypeRef::Bytes)))];
    let type_defs = [client("speech", TypeRef::Bytes)];
    let ir = CallIr {
        functions: &functions,
        type_defs: &type_defs,
    };
    let mut e2e = E2eConfig {
        call: byte_call("speech", false),
        ..E2eConfig::default()
    };
    e2e.call.overrides.insert(
        "c".into(),
        crate::core::config::e2e::CallOverride {
            client_factory: Some("create_client".into()),
            ..Default::default()
        },
    );

    let info = resolve_fixture_call_info(&Fixture::default(), &e2e, &ResolvedCrateConfig::default(), "c", ir);

    assert!(info.result_is_bytes);
    assert!(!info.result_is_option);
}
