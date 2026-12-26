//! C FFI binding generator backend for alef.

pub(crate) mod gen_bindings;
pub mod gen_bridge_field;
pub(crate) mod gen_visitor;
/// Test-only: the shared handle-ABI stamp assertion every hand-declaring
/// backend's stamp test calls. Lives here because the FFI backend owns the
/// authoritative handle representation. ~keep
#[cfg(test)]
pub(crate) mod handle_abi_stamp;
pub(crate) mod template_env;
pub mod trait_bridge;
pub mod type_map;

pub use gen_bindings::FfiBackend;

/// The name of the trailing cancel-token parameter of a cancellable export. It steps aside when
/// the wrapped function already takes a `cancel_token` of its own.
pub(crate) fn cancel_token_param(params: &[crate::core::ir::ParamDef]) -> &'static str {
    if params.iter().any(|param| param.name == "cancel_token") {
        "cancellation_token"
    } else {
        "cancel_token"
    }
}
