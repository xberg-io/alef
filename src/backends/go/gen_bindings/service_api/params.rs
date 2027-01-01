//! How service parameters cross cgo.

use super::typeref_to_c_type;
use crate::backends::ffi::type_map::is_fieldless;
use crate::backends::go::gen_bindings::methods::{GoParamCtx, SplitBytesInputs, gen_param_to_c};
use crate::backends::go::gen_bindings::types::{GoEnumRepresentation, go_enum_representation};
use crate::codegen::c_consumer;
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
    !api.services.is_empty()
}

/// Whether `ty` is a type or enum of the surface, which crosses as the method wrappers pass it.
pub(super) fn is_surface_type(ty: &TypeRef, api: &ApiSurface) -> bool {
    matches!(ty, TypeRef::Named(name)
        if api.types.iter().any(|t| t.name == *name) || api.enums.iter().any(|e| e.name == *name))
}

/// Whether the parameter is an `Option` string or primitive, which Go passes as a pointer.
pub(super) fn is_optional_value(param: &ParamDef) -> bool {
    param.optional && matches!(param.ty, TypeRef::String | TypeRef::Primitive(_))
}

/// Whether the parameter is converted by [`named_param_setup`] ahead of the call rather than inline.
/// A string is, so the C copy has a name to free.
pub(super) fn needs_setup(param: &ParamDef, api: &ApiSurface) -> bool {
    matches!(param.ty, TypeRef::String) || is_surface_type(&param.ty, api) || is_optional_value(param)
}

/// The statements converting each string and named parameter to what the C function takes, as the method
/// wrappers do. A string becomes a C copy that is freed, and an opaque type its handle. A fieldless enum
/// becomes its discriminant, and a record or data enum a handle built from JSON. An optional string or
/// primitive becomes the C value or its absent sentinel. `fail` is the text before the error in an early
/// `return`, or `None` if the method returns none.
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
    let ffi_param_enum_names: HashSet<String> = api
        .enums
        .iter()
        .filter(|e| is_fieldless(e))
        .map(|e| e.name.clone())
        .collect();
    params
        .filter(|param| needs_setup(param, api))
        .map(|param| {
            // The method wrappers guard only an optional data enum against `nil`, leaving its handle
            // zero. A service takes an absent record the same way, and an absent opaque handle too.
            let mut nil_guarded: HashSet<String> = api.enums.iter().map(|e| e.name.clone()).collect();
            if param.optional
                && let TypeRef::Named(name) = &param.ty
            {
                if opaque_names.contains(name.as_str()) {
                    return crate::backends::go::template_env::render(
                        "param_optional_opaque.jinja",
                        crate::alef_context! {
                            c_name => go_param_name(&format!("c_{}", param.name)),
                            c_type => c_consumer::handle_type(ffi_prefix),
                            go_param => go_param_name(&param.name),
                        },
                    );
                }
                nil_guarded.insert(name.clone());
            }
            let context = GoParamCtx {
                err_return_prefix: fail.unwrap_or_default(),
                can_return_error: fail.is_some(),
                ffi_prefix,
                opaque_names: &opaque_names,
                ffi_param_enum_names: &ffi_param_enum_names,
                enum_names: &nil_guarded,
                split_bytes: &split_bytes,
            };
            gen_param_to_c(param, &context)
        })
        .collect()
}

/// The Go type of a service parameter. A record takes a pointer where `record_pointer` is set, and
/// an optional parameter takes one unless its Go type is already nilable (an interface or a
/// `json.RawMessage` enum), matching the `nil` comparison [`named_param_setup`] emits.
pub(super) fn service_go_param_type(param: &ParamDef, api: &ApiSurface, record_pointer: bool) -> String {
    let go_type = super::typeref_to_go_type(&param.ty);
    if is_optional_value(param) {
        return format!("*{go_type}");
    }
    let TypeRef::Named(name) = &param.ty else {
        return go_type;
    };
    let record = api.types.iter().any(|t| t.name == *name);
    let nilable = api.enums.iter().find(|e| e.name == *name).is_some_and(|e| {
        matches!(
            go_enum_representation(e),
            GoEnumRepresentation::DataInterface | GoEnumRepresentation::RawMessage
        )
    });
    let optional = param.optional && is_surface_type(&param.ty, api) && !nilable;
    if optional || (record_pointer && record) {
        format!("*{go_type}")
    } else {
        go_type
    }
}
