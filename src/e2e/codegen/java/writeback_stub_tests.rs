//! A trait-bridge method with a `&mut T` DTO parameter returns the updated `T` on the interface,
//! so the stub implementing it must too.

use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeRef};
use crate::e2e::fixture::Fixture;

use super::args::{JavaArgsContext, build_args_and_setup};
use super::emit_test_backend;

fn post_processor_method() -> MethodDef {
    let param = |name: &str, ty: &str, is_mut: bool| ParamDef {
        name: name.into(),
        ty: TypeRef::Named(ty.into()),
        is_ref: true,
        is_mut,
        ..Default::default()
    };
    MethodDef {
        name: "process".into(),
        params: vec![param("doc", "Doc", true), param("cfg", "Settings", false)],
        return_type: TypeRef::Unit,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    }
}

#[test]
fn a_writeback_stub_returns_the_document_the_interface_declares() {
    let bridge = TraitBridgeConfig {
        trait_name: "PostProcessor".into(),
        ..Default::default()
    };
    let fixture = Fixture {
        id: "register_post_processor".into(),
        ..Default::default()
    };
    let method = post_processor_method();

    let setup = emit_test_backend(&bridge, &[&method], &fixture, "dev.example").setup_block;

    assert!(
        setup.contains("public dev.example.Doc process(dev.example.Doc doc, dev.example.Settings cfg) {"),
        "{setup}"
    );
    assert!(setup.contains("return doc;"), "{setup}");
    assert!(!setup.contains("void process"), "{setup}");
}

/// An opaque `&mut` handle is not written back, so the interface keeps `void` and the stub with it.
#[test]
fn an_opaque_mutable_parameter_keeps_the_void_stub_signature() {
    use crate::core::ir::TypeDef;
    let config = crate::core::config::ResolvedCrateConfig {
        trait_bridges: vec![TraitBridgeConfig {
            trait_name: "PostProcessor".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let type_defs = [
        TypeDef {
            name: "PostProcessor".into(),
            methods: vec![post_processor_method()],
            is_trait: true,
            ..Default::default()
        },
        TypeDef {
            name: "Doc".into(),
            is_opaque: true,
            ..Default::default()
        },
        TypeDef {
            name: "Settings".into(),
            ..Default::default()
        },
    ];
    let fixture: Fixture =
        serde_json::from_value(serde_json::json!({ "id": "register_post_processor", "description": "d", "input": {} }))
            .expect("fixture");
    let arg = crate::e2e::config::ArgMapping {
        name: "backend".into(),
        field: "input.backend".into(),
        arg_type: "test_backend".into(),
        optional: false,
        owned: false,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: Some("PostProcessor".into()),
    };
    let mut teardown = String::new();

    let (setup, _) = build_args_and_setup(
        &[arg],
        JavaArgsContext {
            class_name: "Sample",
            options_type: None,
            fixture: &fixture,
            adapter_request_type: None,
            owner_handle_is_receiver: false,
            config: &config,
            type_defs: &type_defs,
            enums: &[],
            target_params: crate::e2e::codegen::call_ir::TargetParams::IrAbsent,
            teardown_block: &mut teardown,
        },
    );
    let setup = setup.join("\n");

    assert!(setup.contains("public void process("), "{setup}");
}
