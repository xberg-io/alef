//! A trait-bridge method with a `&mut T` DTO parameter returns the updated `T` on the interface,
//! so the stub implementing it must too.

use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeRef};
use crate::e2e::fixture::Fixture;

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
