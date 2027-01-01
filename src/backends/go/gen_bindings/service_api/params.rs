//! How service parameters cross cgo.

use super::{typeref_to_c_type, typeref_to_go_type};
use crate::backends::ffi::type_map::is_fieldless;
use crate::backends::go::gen_bindings::methods::{GoParamCtx, SplitBytesInputs, gen_param_to_c};
use crate::codegen::naming::go_param_name;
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
    !api.services.is_empty() && (api.enums.iter().any(|e| !is_fieldless(e)) || api.types.iter().any(|t| !t.is_opaque))
}

/// Whether the parameter is converted by statements ahead of the call rather than inline.
fn needs_setup(param: &ParamDef) -> bool {
    matches!(param.ty, TypeRef::String | TypeRef::Named(_))
}

/// The Go type of a parameter. A wrapped type is a pointer where `pointer_to_wrapped` is set, and
/// an `Option` of anything converted by [`param_setup`] is a pointer everywhere.
pub(super) fn go_param_type(param: &ParamDef, api: &ApiSurface, pointer_to_wrapped: bool) -> String {
    let go_type = typeref_to_go_type(&param.ty);
    let wrapped = matches!(&param.ty, TypeRef::Named(name) if api.types.iter().any(|t| t.name == *name));
    if (param.optional && needs_setup(param)) || (pointer_to_wrapped && wrapped) {
        format!("*{go_type}")
    } else {
        go_type
    }
}

/// The expression passed to the C function, naming what [`param_setup`] declared.
pub(super) fn c_arg_expr(param: &ParamDef) -> String {
    if needs_setup(param) {
        go_param_name(&format!("c_{}", param.name))
    } else {
        cgo_cast(&go_param_name(&param.name), &param.ty)
    }
}

/// The statements converting each string, struct and enum parameter to what the C function takes,
/// as the method wrappers do, freeing what they allocate.
/// `fail` is the text before the error in an early `return`, or `None` if the method returns none.
pub(super) fn param_setup<'a>(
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
    // These names cross as handles whose absence is zero, which the service FFI reads for a
    // struct as for a data enum. ~keep
    let enum_names: HashSet<String> = api
        .enums
        .iter()
        .map(|e| e.name.clone())
        .chain(api.types.iter().map(|t| t.name.clone()))
        .collect();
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
        .filter(|param| needs_setup(param))
        .map(|param| gen_param_to_c(param, &context))
        .collect()
}
