//! `CancellationToken` overloads for async calls.
//!
//! The FFI crate exports a `<symbol>_cancellable` sibling for every async export, taking one
//! trailing cancel-token handle. An eligible async wrapper gets an overload with a required
//! `CancellationToken`; the overload calls the sibling through a `NativeCancelScope`, which trips
//! the native token when the managed one is cancelled. The token-less signature is unchanged.
//!
//! The token is deliberately not handed to `Task.Run`: a delegate that never starts would skip the
//! cleanup inside it. An already cancelled token trips the native one on registration instead.

use super::super::template_env::render;
use super::files::csharp_file_header;
use crate::codegen::c_consumer;
use crate::codegen::generators::trait_bridge::{find_bridge_field, is_trait_bridge_managed_fn};
use crate::core::config::{HostCapsuleTypeConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef};
use heck::ToLowerCamelCase;
use std::collections::{HashMap, HashSet};

/// The P/Invoke name suffix of a cancellable sibling.
pub(super) const NATIVE_SUFFIX: &str = "Cancellable";

/// The trailing parameter of a cancellable overload. Fully qualified, so no file needs the using.
pub(super) const PARAMETER: &str = "global::System.Threading.CancellationToken cancellationToken";

/// The argument the cancellable native call takes last.
pub(super) const TOKEN_ARGUMENT: &str = "cancelScope.Token";

/// Identifiers the overload declares itself.
const DECLARED_NAMES: [&str; 2] = ["cancellationToken", "cancelScope"];

fn names_are_free(params: &[ParamDef]) -> bool {
    !params
        .iter()
        .any(|param| DECLARED_NAMES.contains(&param.name.to_lower_camel_case().as_str()))
}

/// The statement that opens the token scope inside the overload's `Task.Run` body.
pub(super) fn scope_statement(indent: &str) -> String {
    format!("{indent}using var cancelScope = new NativeCancelScope(cancellationToken);\n")
}

/// The statement that turns a cancelled native result into `OperationCanceledException`, run
/// before the result is judged: an optional return would otherwise read it as an absent value.
pub(super) fn check_statement(indent: &str) -> String {
    format!("{indent}cancelScope.ThrowIfCancelled();\n")
}

pub(super) fn method_is_cancellable(method: &MethodDef) -> bool {
    c_consumer::has_cancellable_variant(
        method.is_async,
        method.error_type.is_some(),
        &method.return_type,
        method.receiver.as_ref(),
    ) && names_are_free(&method.params)
}

/// Capsule, bytes, owned-buffer and options-field-bridge wrappers are built on other call paths
/// and get no overload.
pub(super) fn function_is_cancellable(
    func: &FunctionDef,
    api: &ApiSurface,
    prefix: &str,
    trait_bridges: &[TraitBridgeConfig],
    capsule_types: &HashMap<String, HostCapsuleTypeConfig>,
) -> bool {
    c_consumer::has_cancellable_variant(func.is_async, func.error_type.is_some(), &func.return_type, None)
        && names_are_free(&func.params)
        && !func.sanitized
        && !func.return_type.returns_bytes_out_params()
        && !super::is_capsule_return(&func.return_type, capsule_types)
        && !is_trait_bridge_managed_fn(&func.name, trait_bridges)
        && find_bridge_field(func, &api.types, trait_bridges).is_none()
        && crate::codegen::shared::split_bytes_owned_param(func, api, prefix).is_none()
}

/// Whether any wrapper in the package gets an overload, and so needs the token API.
pub(super) fn has_cancellable_calls(
    api: &ApiSurface,
    prefix: &str,
    trait_bridges: &[TraitBridgeConfig],
    capsule_types: &HashMap<String, HostCapsuleTypeConfig>,
    streaming_methods: &HashSet<String>,
    exclude_functions: &HashSet<String>,
) -> bool {
    api.functions.iter().any(|func| {
        !exclude_functions.contains(&func.name)
            && function_is_cancellable(func, api, prefix, trait_bridges, capsule_types)
    }) || api
        .types
        .iter()
        .filter(|typ| typ.is_opaque && !typ.is_trait)
        .flat_map(|typ| typ.methods.iter())
        .any(|method| !streaming_methods.contains(&method.name) && method_is_cancellable(method))
}

/// Append the cancel token to a finished `[DllImport]` declaration, after any out-parameters,
/// because the FFI sibling takes it last.
pub(super) fn with_token_parameter(declaration: &str) -> String {
    let (head, tail) = declaration
        .rsplit_once(");")
        .expect("a P/Invoke declaration ends with `);`");
    let head = head.trim_end();
    let separator = if head.ends_with('(') { "" } else { "," };
    format!("{head}{separator}\n        ulong cancelToken\n    );{tail}")
}

/// `NativeCancelScope.cs`: owns one native cancel token for the duration of one call.
pub(super) fn scope_file(namespace: &str) -> String {
    let mut out = csharp_file_header();
    out.push_str(&render(
        "native_cancel_scope.jinja",
        crate::alef_context! {
            namespace,
            cancelled_code => ApiSurface::FFI_ERROR_CODE_CANCELLED,
        },
    ));
    out
}

#[cfg(test)]
mod tests;
