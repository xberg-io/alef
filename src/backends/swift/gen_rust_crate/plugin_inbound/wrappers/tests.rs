use super::emit_inbound_wrapper;
use crate::core::config::{BridgeBinding, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef, TypeRef};

fn method(name: &str, return_type: TypeRef, has_default_impl: bool) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        return_type,
        receiver: Some(ReceiverKind::Ref),
        has_default_impl,
        ..Default::default()
    }
}

fn renderer_fixture() -> (TypeDef, ApiSurface, TraitBridgeConfig) {
    let trait_def = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "fixture_core::Renderer".to_string(),
        is_trait: true,
        methods: vec![
            method("capabilities", TypeRef::Named("Capabilities".to_string()), true),
            MethodDef {
                returns_ref: true,
                ..method("borrowed_slice", TypeRef::String, true)
            },
        ],
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "fixture_core".to_string(),
        types: vec![trait_def.clone()],
        ..Default::default()
    };
    let config = TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        bind_via: BridgeBinding::FunctionParam,
        ..Default::default()
    };
    (trait_def, api, config)
}

/// #1121: the wrapper forwards a defaulted method through a sentinel guard and emits the
/// shared default delegate that runs the trait's Rust default when Swift omitted it. A
/// non-forwardable defaulted method stays out of the impl so its trait default always runs.
#[test]
fn function_param_wrapper_emits_default_delegate_and_skips_non_forwardable_default() {
    let (trait_def, api, config) = renderer_fixture();
    let output = emit_inbound_wrapper(
        &trait_def,
        &config,
        &api,
        "fixture_core",
        &std::collections::HashMap::new(),
        "Error",
        "Error::new(\"{msg}\")",
    );

    assert!(
        output.contains("alef_bridge_last_call_was_default"),
        "defaulted method must read the Swift box sentinel:\n{output}"
    );
    assert!(
        output.contains(
            "if __alef_is_default {\n            return SwiftRendererWrapperDefaultCapabilities(self).capabilities();"
        ),
        "omitted host method must route to the default delegate:\n{output}"
    );
    assert!(
        output.contains("struct SwiftRendererWrapperDefaultCapabilities<'a>(&'a SwiftRendererWrapper);"),
        "the shared default delegate must be emitted for the forwarded method:\n{output}"
    );
    assert!(
        output.contains("impl fixture_core::Renderer for SwiftRendererWrapperDefaultCapabilities<'_>"),
        "delegate must implement the trait default:\n{output}"
    );
    assert!(
        !output.contains("fn borrowed_slice"),
        "a returns_ref defaulted method must be omitted so the Rust trait default runs:\n{output}"
    );
}
