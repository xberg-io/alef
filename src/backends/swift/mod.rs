//! Swift binding generator backend for alef.
//!
//! Phase 2A skeleton: registers `SwiftBackend` targeting Apple platforms
//! (macOS, iOS, tvOS, watchOS, visionOS). Linux Swift uses the same backend
//! with a separate CI matrix; no platform-specific codegen is needed here.
//! Real codegen (swift-bridge wiring, type generation) lands in Phase 2B.

pub mod gen_bindings;
pub mod gen_rust_crate;
pub mod naming;
pub(crate) mod owned_vector_inputs;
mod template_env;
pub(crate) mod type_map;
mod wrapper_tests;

pub use gen_bindings::SwiftBackend;
pub(crate) use gen_bindings::swift_trait_forwarder_name;

#[cfg(test)]
mod tests;

// `gen_bindings/dto.rs` is at its recorded file-size ceiling and `gen_bindings/mod.rs` is at the
// 1,000-line cap, so the named-`#[serde(default = "path")]` deferral coverage lives here.
#[cfg(test)]
mod named_serde_default_tests;

/// Whether a Rust-defaulted trait method participates in Swift's optional-override
/// protocol extension and sentinel guard. Shapes Swift cannot route through the default
/// delegate (borrowed returns, `&mut self`) stay required on the protocol and are
/// forwarded unconditionally by the Rust wrapper, preserving existing Swift overrides.
pub(crate) fn is_forwardable_defaulted_method(method: &crate::core::ir::MethodDef) -> bool {
    method.trait_source.is_none()
        && method.has_default_impl
        && !method.returns_ref
        && matches!(method.receiver, None | Some(crate::core::ir::ReceiverKind::Ref))
}

pub(crate) fn signatures_reference_named<'a>(
    types: impl IntoIterator<Item = &'a crate::core::ir::TypeDef>,
    functions: impl IntoIterator<Item = &'a crate::core::ir::FunctionDef>,
    name: &str,
) -> bool {
    let function_references = functions.into_iter().any(|function| {
        function.return_type.references_named(name)
            || function.params.iter().any(|param| param.ty.references_named(name))
    });
    function_references
        || types.into_iter().any(|ty| {
            ty.fields.iter().any(|field| field.ty.references_named(name))
                || ty.methods.iter().any(|method| {
                    method.return_type.references_named(name)
                        || method.params.iter().any(|param| param.ty.references_named(name))
                })
        })
}
