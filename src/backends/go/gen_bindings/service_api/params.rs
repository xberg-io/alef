//! How service parameters cross cgo.

use super::typeref_to_c_type;
use crate::backends::ffi::type_map::is_fieldless;
use crate::backends::go::gen_bindings::methods::{GoParamCtx, SplitBytesInputs, gen_param_to_c};
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};
use std::collections::HashSet;

/// A cgo conversion names a C type through the `C` pseudo-package.
pub(super) fn cgo_cast(param_name: &str, ty: &TypeRef) -> String {
    let c_type = typeref_to_c_type(ty);
    match ty {
        TypeRef::Primitive(_) => format!("C.{c_type}({param_name})"),
        _ => format!("{c_type}({param_name})"),
    }
}

/// Whether `service.go` may call `wrapLastError`, which the binding file declares.
pub(in crate::backends::go::gen_bindings) fn needs_last_error_wrapper(api: &ApiSurface) -> bool {
    !api.services.is_empty()
}

/// Whether `ty` is a type or enum of the surface, which crosses as the method wrappers pass it.
pub(super) fn is_surface_type(ty: &TypeRef, api: &ApiSurface) -> bool {
    matches!(ty, TypeRef::Named(name)
        if api.types.iter().any(|t| t.name == *name) || api.enums.iter().any(|e| e.name == *name))
}

/// The statements converting each named parameter to what the C function takes, as the method
/// wrappers do: an opaque type to its handle, a fieldless enum to its discriminant, and a record or
/// data enum to a handle built from JSON. `fail` is the text before the error in an early `return`,
/// or `None` if the method returns none.
pub(super) fn named_param_setup<'a>(
    params: impl Iterator<Item = &'a ParamDef>,
    api: &ApiSurface,
    ffi_prefix: &str,
    fail: Option<&str>,
) -> String {
    let opaque_names: HashSet<&str> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.as_str())
        .collect();
    let split_bytes = SplitBytesInputs::default();
    let enum_names: HashSet<String> = api.enums.iter().map(|e| e.name.clone()).collect();
    let ffi_param_enum_names: HashSet<String> = api
        .enums
        .iter()
        .filter(|e| is_fieldless(e))
        .map(|e| e.name.clone())
        .collect();
    let context = GoParamCtx {
        err_return_prefix: fail.unwrap_or_default(),
        can_return_error: fail.is_some(),
        ffi_prefix,
        opaque_names: &opaque_names,
        ffi_param_enum_names: &ffi_param_enum_names,
        enum_names: &enum_names,
        split_bytes: &split_bytes,
    };
    params
        .filter(|param| is_surface_type(&param.ty, api))
        .map(|param| gen_param_to_c(param, &context))
        .collect()
}
