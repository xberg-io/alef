//! Cancellable overloads for blocking calls into async Rust.
//!
//! The FFI crate exports a `<symbol>_cancellable` sibling for every async export, taking one
//! trailing cancel-token handle. An eligible wrapper gets an overload with a trailing
//! `NativeCancellationToken` that calls the sibling; `cancel()` from another thread aborts the
//! call, which throws `OperationCancelledException`. The token-less signature is unchanged.
//!
//! The handles are nullable, so a symbol the cdylib does not export fails only a call that needs
//! it, never class initialization.

use super::marshal::gen_function_descriptor;
use crate::backends::java::template_env::render;
use crate::codegen::c_consumer;
use crate::codegen::generators::trait_bridge::find_bridge_field;
use crate::core::config::{AdapterPattern, BridgeBinding, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, TypeRef};
use heck::{ToLowerCamelCase, ToSnakeCase};

/// The trailing parameter of a cancellable overload.
pub(super) const PARAMETER: &str = "final NativeCancellationToken cancellationToken";

/// The argument the caller of a cancellable overload passes on.
pub(super) const PARAMETER_NAME: &str = "cancellationToken";

/// The argument the cancellable native call takes last.
pub(super) const ARGUMENT: &str = "cancellationToken.handle()";

/// The `NativeLib` field suffix of a cancellable sibling.
pub(super) const HANDLE_SUFFIX: &str = "_CANCELLABLE";

fn name_is_free(params: &[ParamDef]) -> bool {
    !params
        .iter()
        .any(|param| param.name.to_lower_camel_case() == PARAMETER_NAME)
}

fn method_has_sibling(method: &MethodDef) -> bool {
    c_consumer::has_cancellable_variant(
        method.is_async,
        method.error_type.is_some(),
        &method.return_type,
        method.receiver.as_ref(),
    )
}

fn function_has_sibling(func: &FunctionDef) -> bool {
    c_consumer::has_cancellable_variant(func.is_async, func.error_type.is_some(), &func.return_type, None)
}

pub(super) fn method_is_cancellable(method: &MethodDef) -> bool {
    method_has_sibling(method) && name_is_free(&method.params)
}

/// Whether a free function gets an overload, in the FFI class and in the facade alike. Capsule,
/// options-field-bridge and owned-batch wrappers are built on other call paths and get none.
pub(super) fn function_is_cancellable(
    func: &FunctionDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    prefix: &str,
) -> bool {
    let is_capsule = matches!(&func.return_type, TypeRef::Named(name)
        if config.java.as_ref().is_some_and(|java| java.capsule_types.contains_key(name.as_str())));
    let ffi_excluded = config
        .ffi
        .as_ref()
        .is_some_and(|ffi| ffi.exclude_functions.contains(&func.name));
    let bridges: Vec<_> = config.trait_bridges_for(Language::Java).cloned().collect();
    let takes_bridge_options = bridges.iter().any(|bridge| {
        bridge.bind_via == BridgeBinding::OptionsField
            && bridge.options_type.as_deref().is_some_and(|options| {
                func.params.iter().any(|param| match &param.ty {
                    TypeRef::Named(name) => name == options,
                    TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if name == options),
                    _ => false,
                })
            })
    });
    function_has_sibling(func)
        && name_is_free(&func.params)
        && !func.sanitized
        && !is_capsule
        && !ffi_excluded
        && !takes_bridge_options
        && find_bridge_field(func, &api.types, &bridges).is_none()
        && crate::codegen::shared::split_bytes_batch_param(func, api, prefix).is_none()
}

/// Whether the package needs the token class and its native handles.
pub(super) fn has_cancellable_calls(api: &ApiSurface, config: &ResolvedCrateConfig) -> bool {
    let is_stream = |owner: &str, method: &str| {
        config.adapters.iter().any(|adapter| {
            matches!(adapter.pattern, AdapterPattern::Streaming)
                && adapter.owner_type.as_deref() == Some(owner)
                && adapter.name.to_snake_case() == method.to_snake_case()
        })
    };
    api.functions.iter().any(function_has_sibling)
        || api
            .types
            .iter()
            .filter(|typ| typ.is_opaque && !typ.is_trait)
            .any(|typ| {
                typ.methods
                    .iter()
                    .any(|method| method_has_sibling(method) && !is_stream(&typ.name, &method.name))
            })
}

/// The `NativeLib` handle of a primary export's cancellable sibling: the primary's layouts plus
/// the token, which the sibling takes last.
pub(super) fn sibling_handle(handle_name: &str, ffi_name: &str, return_layout: &str, params: &[String]) -> String {
    let mut params = params.to_vec();
    params.push("ValueLayout.JAVA_LONG".to_string());
    nullable_handle(
        &format!("{handle_name}{HANDLE_SUFFIX}"),
        &c_consumer::cancellable_symbol(ffi_name),
        &gen_function_descriptor(return_layout, &params),
    )
}

/// The `NativeLib` handles of the token API, as `(symbol, declaration)`.
pub(super) fn token_handles(prefix: &str) -> [(String, String); 3] {
    let prefix_upper = prefix.to_uppercase();
    [
        (
            "CANCEL_TOKEN_NEW",
            c_consumer::cancel_token_new_symbol(prefix),
            "FunctionDescriptor.of(ValueLayout.JAVA_LONG)",
        ),
        (
            "CANCEL_TOKEN_CANCEL",
            c_consumer::cancel_token_cancel_symbol(prefix),
            "FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.JAVA_LONG)",
        ),
        (
            "CANCEL_TOKEN_FREE",
            c_consumer::cancel_token_free_symbol(prefix),
            "FunctionDescriptor.ofVoid(ValueLayout.JAVA_LONG)",
        ),
    ]
    .map(|(suffix, symbol, layout)| {
        let declaration = nullable_handle(&format!("{prefix_upper}_{suffix}"), &symbol, layout);
        (symbol, declaration)
    })
}

fn nullable_handle(handle_name: &str, ffi_name: &str, layout: &str) -> String {
    render(
        "method_handle_nullable.jinja",
        crate::alef_context! { handle_name, ffi_name, layout },
    )
}

/// `NativeCancellationToken.java`.
pub(super) fn token_class(package: &str, prefix: &str) -> String {
    let header = crate::core::hash::header(crate::core::hash::CommentStyle::DoubleSlash);
    render(
        "native_cancellation_token.jinja",
        crate::alef_context! { header, package, prefix_upper => prefix.to_uppercase() },
    )
}

#[cfg(test)]
mod tests;
