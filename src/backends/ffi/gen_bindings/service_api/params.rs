//! How service parameters cross the C ABI.

use super::{render, typeref_to_rust_ffi_type};
use crate::backends::ffi::gen_bindings::functions::optional_primitive_sentinel;
use crate::backends::ffi::type_map::is_fieldless;
use crate::codegen::conversions::core_enum_path;
use crate::codegen::naming::pascal_to_snake;
use crate::core::ir::{ApiSurface, ParamDef, PrimitiveType, TypeRef};

/// A C-ABI binding for one non-callback parameter (registration metadata or entrypoint param).
pub(super) struct FfiParamBinding {
    /// The Rust `extern "C"` parameter declaration (`name: type`).
    pub(super) decl: String,
    /// A statement (possibly empty) that rebinds the raw value to a usable owned Rust value.
    pub(super) conversion: String,
    /// The expression to pass at the call site.
    pub(super) arg: String,
    /// Whether the raw parameter is a pointer that must be null-checked before use.
    pub(super) pointer: bool,
}

/// The names of the parameters `param_decl_suffix` declares, to forward them in a delegating call.
pub(super) fn param_name_suffix(bindings: &[FfiParamBinding]) -> String {
    bindings
        .iter()
        .filter_map(|binding| binding.decl.split_once(':'))
        .map(|(name, _)| format!(", {name}"))
        .collect()
}

pub(super) fn param_decl_suffix(bindings: &[FfiParamBinding]) -> String {
    bindings
        .iter()
        .map(|binding| format!(",\n    {}", binding.decl))
        .collect()
}

pub(super) fn pointer_null_checks<'a>(
    params: impl Iterator<Item = &'a ParamDef>,
    bindings: &[FfiParamBinding],
    null_return: &str,
) -> String {
    params
        .zip(bindings)
        .filter(|(_, binding)| binding.pointer)
        .map(|(param, _)| {
            render(
                "service_api_null_check.rs.jinja",
                crate::alef_context! { name => param.name.clone(), null_return => null_return.to_owned() },
            )
        })
        .collect()
}

pub(super) fn conversion_body(bindings: &[FfiParamBinding], add_trailing_blank: bool) -> String {
    let mut body: String = bindings.iter().map(|binding| binding.conversion.as_str()).collect();
    if add_trailing_blank && bindings.iter().any(|binding| !binding.conversion.is_empty()) {
        body.push('\n');
    }
    body
}

/// A parameter the host passes as a handle, cloned out of the registry.
fn handle_binding(name: &str, core_path: &str, failure_return: &str) -> FfiParamBinding {
    FfiParamBinding {
        decl: format!("{name}: AlefHandle"),
        conversion: format!(
            "    let {name} = match with_handle::<{core_path}, _>({name}, Clone::clone) {{\n        \
             Ok(value) => value,\n        \
             Err(error) => {{ set_handle_error(&error); return {failure_return}; }}\n    \
             }};\n"
        ),
        arg: name.to_owned(),
        pointer: false,
    }
}

/// [`required_param_binding`], where an absent `Option` enum crosses as `-1`, an absent `Option`
/// handle as `0`, and an absent string or primitive as [`optional_value_binding`] describes.
pub(super) fn ffi_param_binding(
    p: &ParamDef,
    core_import: &str,
    api: &ApiSurface,
    failure_return: &str,
) -> FfiParamBinding {
    if p.optional
        && let Some(binding) = optional_value_binding(p, core_import)
    {
        return binding;
    }
    let binding = required_param_binding(p, core_import, api, failure_return);
    let absent = match binding.decl.split_once(": ") {
        Some((_, "i32")) if matches!(p.ty, TypeRef::Named(_)) => "-1",
        Some((_, "AlefHandle")) => "0",
        _ => return binding,
    };
    if !p.optional {
        return binding;
    }
    FfiParamBinding {
        conversion: format!(
            "    let {0} = if {0} == {absent} {{\n        None\n    }} else {{\n    {1}        \
             Some({0})\n    }};\n",
            p.name, binding.conversion
        ),
        ..binding
    }
}

/// An `Option` string or primitive, with the absent values the free functions use: a null string,
/// a negative `bool`, `NaN` for a float and the type's maximum for an integer.
fn optional_value_binding(p: &ParamDef, core_import: &str) -> Option<FfiParamBinding> {
    let name = &p.name;
    let (c_type, conversion, arg) = match &p.ty {
        TypeRef::String => (
            "*const c_char".to_owned(),
            format!(
                "    let {name} = if {name}.is_null() {{\n        \
                     None\n    \
                 }} else {{\n        \
                     // SAFETY: caller guarantees a valid null-terminated C string.\n        \
                     Some(unsafe {{ CStr::from_ptr({name}) }}.to_string_lossy().into_owned())\n    \
                 }};\n"
            ),
            if p.is_ref {
                format!("{name}.as_deref()")
            } else {
                name.clone()
            },
        ),
        TypeRef::Primitive(PrimitiveType::Bool) => (
            "i32".to_owned(),
            crate::backends::ffi::template_env::render(
                "param_optional_bool_conversion.jinja",
                crate::alef_context! { rs_name => name.clone(), name => name.clone() },
            ),
            name.clone(),
        ),
        TypeRef::Primitive(primitive) => (
            typeref_to_rust_ffi_type(&p.ty, core_import),
            crate::backends::ffi::template_env::render(
                "param_optional_numeric_conversion.jinja",
                crate::alef_context! {
                    rs_name => name.clone(),
                    name => name.clone(),
                    max_val => optional_primitive_sentinel(primitive),
                    is_float => matches!(primitive, PrimitiveType::F32 | PrimitiveType::F64),
                },
            ),
            name.clone(),
        ),
        _ => return None,
    };
    Some(FfiParamBinding {
        decl: format!("{name}: {c_type}"),
        conversion: format!("{}\n", conversion.trim_end()),
        arg,
        pointer: false,
    })
}

/// Bind a non-callback parameter to its C-ABI form.
///
/// - `String` crosses as `*const c_char` and is rebound to an owned `String`.
/// - A fieldless enum crosses as its `i32` discriminant.
/// - A data enum crosses as a handle.
/// - A `Named` type this surface wraps crosses as a `*mut {core}::{name}` opaque pointer and is
///   reconstructed (consumed) via `Box::from_raw`.
/// - Everything else crosses by value via [`typeref_to_rust_ffi_type`].
fn required_param_binding(p: &ParamDef, core_import: &str, api: &ApiSurface, failure_return: &str) -> FfiParamBinding {
    match &p.ty {
        TypeRef::String => FfiParamBinding {
            decl: format!("{}: *const c_char", p.name),
            conversion: format!(
                "    let {0} = if {0}.is_null() {{\n        \
                     String::new()\n    \
                 }} else {{\n        \
                     // SAFETY: caller guarantees a valid null-terminated C string.\n        \
                     unsafe {{ CStr::from_ptr({0}) }}.to_string_lossy().into_owned()\n    \
                 }};\n",
                p.name
            ),
            arg: p.name.clone(),
            pointer: true,
        },
        TypeRef::Named(n) if api.enums.iter().any(|e| e.name == *n && is_fieldless(e)) => FfiParamBinding {
            decl: format!("{}: i32", p.name),
            conversion: format!(
                "    let Some({0}) = super::{1}_from_i32_rs({0}) else {{\n        \
                 set_last_error(ALEF_FFI_INVALID_ARGUMENT_ERROR, \"invalid discriminant for {2}\");\n        \
                 return {failure_return};\n    \
                 }};\n",
                p.name,
                pascal_to_snake(n),
                n
            ),
            arg: p.name.clone(),
            pointer: false,
        },
        TypeRef::Named(n) if api.types.iter().any(|t| t.name == *n) => {
            handle_binding(&p.name, &format!("{core_import}::{n}"), failure_return)
        }
        TypeRef::Named(n) if let Some(data_enum) = api.enums.iter().find(|e| e.name == *n) => {
            handle_binding(&p.name, &core_enum_path(data_enum, core_import), failure_return)
        }
        _ => FfiParamBinding {
            decl: format!("{}: {}", p.name, typeref_to_rust_ffi_type(&p.ty, core_import)),
            conversion: String::new(),
            arg: p.name.clone(),
            pointer: false,
        },
    }
}
