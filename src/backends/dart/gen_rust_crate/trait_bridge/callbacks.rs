use crate::core::ir::MethodDef;

use super::excluded::substitute_excluded_carriers_in_rust_type;
use crate::backends::dart::gen_rust_crate::conversions::frb_rust_type_excluded_aware;
use crate::backends::dart::trait_methods::is_optional_callback_method;

/// Build the callback closure type stored in the bridge struct field.
///
/// Closures always accept **owned** FRB-friendly mirror types (the Dart FFI layer
/// decodes arguments as mirror types, not source-crate types). Returns a
/// `DartFnFuture<T>` wrapping the FRB-friendly mirror return type.
///
/// For excluded named types, substitutes the JSON-backed bridge
/// type so FRB generates a constructible Dart object without exposing the internal
/// Rust struct as a public DTO.
///
/// Example: `Arc<dyn Fn(Vec<u8>, OcrConfig) -> DartFnFuture<HiddenDocumentBridge> + Send + Sync>`
pub(super) fn dart_fn_future_callback_type(
    method: &MethodDef,
    source_crate_name: &str,
    _type_paths: &std::collections::HashMap<String, String>,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let boxed = dart_fn_future_boxed_callback_type(method, source_crate_name, excluded_type_paths);
    if is_optional_callback_method(method) {
        format!("Option<{boxed}>")
    } else {
        boxed
    }
}

/// The shared closure type stored for a method, without the `Option` wrapper
/// applied to Rust-defaulted optional callbacks.
pub(super) fn dart_fn_future_boxed_callback_type(
    method: &MethodDef,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let (params_str, dart_fn_ret) = dart_fn_future_params_and_ret(method, source_crate_name, excluded_type_paths);
    format!("std::sync::Arc<dyn Fn({params_str}) -> {dart_fn_ret} + Send + Sync>")
}

/// Build the factory-parameter closure type for a non-`type_alias` trait bridge.
///
/// FRB v2 only generates Dart-callable function types for closure parameters when
/// the Rust signature uses the bare `impl Fn(...) -> DartFnFuture<R> + Send + Sync
/// + 'static` shape — `Box<dyn Fn(...)>` parameters render as opaque `BoxFn…`
/// classes that cannot be constructed from Dart user code. Closure struct fields
/// are `Arc<dyn Fn(...)>` (see `dart_fn_future_callback_type`); the factory
/// wraps each `impl Fn` argument as it stores it.
///
/// Example: `impl Fn(Vec<u8>, OcrConfig) -> DartFnFuture<HiddenDocumentBridge> + Send + Sync + 'static`
pub(super) fn dart_fn_future_factory_param_type(
    method: &MethodDef,
    source_crate_name: &str,
    _type_paths: &std::collections::HashMap<String, String>,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let (params_str, dart_fn_ret) = dart_fn_future_params_and_ret(method, source_crate_name, excluded_type_paths);
    let inner = format!("impl Fn({params_str}) -> {dart_fn_ret} + Send + Sync + 'static");
    if is_optional_callback_method(method) {
        format!("Option<{inner}>")
    } else {
        inner
    }
}

fn dart_fn_future_params_and_ret(
    method: &MethodDef,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> (String, String) {
    let (params, ret) = dart_fn_future_param_and_return_types(method, source_crate_name, excluded_type_paths);
    (params.join(", "), format!("DartFnFuture<{ret}>"))
}

/// The types one callback takes and resolves to, excluded types replaced by their carriers.
pub(super) fn dart_fn_future_param_and_return_types(
    method: &MethodDef,
    source_crate_name: &str,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> (Vec<String>, String) {
    let params = method
        .params
        .iter()
        .map(|p| {
            let ty = frb_rust_type_excluded_aware(&p.ty, p.optional, excluded_type_paths);
            substitute_excluded_carriers_in_rust_type(&ty, source_crate_name, excluded_type_paths)
        })
        .collect();

    let ret = frb_rust_type_excluded_aware(&method.return_type, false, excluded_type_paths);
    (
        params,
        substitute_excluded_carriers_in_rust_type(&ret, source_crate_name, excluded_type_paths),
    )
}
