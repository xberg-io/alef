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
            MethodDef {
                receiver: Some(ReceiverKind::RefMut),
                ..method("mutate", TypeRef::Unit, true)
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

/// #1121: the wrapper forwards a forwardable defaulted method through a sentinel guard and
/// emits the shared default delegate that runs the trait's Rust default when Swift omitted it.
/// Non-forwardable defaulted methods stay forwarded through their Swift shim, preserving
/// existing host overrides.
#[test]
fn function_param_wrapper_emits_default_delegate_and_forwards_non_forwardable_defaults() {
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
        output.contains("fn borrowed_slice(&self)")
            && output.contains("self.inner.alef_borrowed_slice()")
            && !output.contains("SwiftRendererWrapperDefaultBorrowedSlice"),
        "a borrowed-return defaulted method must keep dispatching to Swift:\n{output}"
    );
    assert!(
        output.contains("fn mutate(&mut self)")
            && output.contains("self.inner.alef_mutate()")
            && !output.contains("SwiftRendererWrapperDefaultMutate"),
        "a &mut self defaulted method must keep dispatching to Swift:\n{output}"
    );
}

/// #1121 compatibility follow-up: an existing Swift override of a defaulted `&mut self`
/// method must still be reached by the wrapper, not replaced by the Rust trait default.
#[test]
fn existing_override_of_defaulted_mut_self_method_reaches_swift() {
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

    let impl_start = output
        .find("impl fixture_core::Renderer for SwiftRendererWrapper")
        .expect("wrapper trait impl");
    let impl_body = &output[impl_start..];
    let mutate_start = impl_body
        .find("fn mutate(&mut self)")
        .expect("defaulted &mut self method must be emitted");
    let mutate_body = &impl_body[mutate_start..];
    assert!(
        mutate_body.contains("self.inner.alef_mutate()"),
        "the &mut self method must invoke the Swift shim:\n{mutate_body}"
    );
    assert!(
        !mutate_body.contains("alef_bridge_last_call_was_default"),
        "a non-forwardable method must not run sentinel fallback before reaching Swift:\n{mutate_body}"
    );
}
