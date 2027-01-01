//! How a registration, configurator or entrypoint parameter crosses the C ABI.

use crate::backends::ffi::type_map::is_fieldless;
use crate::codegen::conversions::core_enum_path;
use crate::codegen::naming::pascal_to_snake;
use crate::core::ir::{ApiSurface, TypeRef};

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

/// Map a `TypeRef` to a Rust FFI-compatible type string.
fn typeref_to_rust_ffi_type(ty: &TypeRef, core_import: &str) -> String {
    match ty {
        TypeRef::String => "*const c_char".to_owned(),
        TypeRef::Char => "c_char".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "bool".to_owned(),
                PrimitiveType::U8 => "u8".to_owned(),
                PrimitiveType::U16 => "u16".to_owned(),
                PrimitiveType::U32 => "u32".to_owned(),
                PrimitiveType::U64 => "u64".to_owned(),
                PrimitiveType::I8 => "i8".to_owned(),
                PrimitiveType::I16 => "i16".to_owned(),
                PrimitiveType::I32 => "i32".to_owned(),
                PrimitiveType::I64 => "i64".to_owned(),
                PrimitiveType::F32 => "f32".to_owned(),
                PrimitiveType::F64 => "f64".to_owned(),
                PrimitiveType::Usize => "usize".to_owned(),
                PrimitiveType::Isize => "isize".to_owned(),
            }
        }
        TypeRef::Bytes => "*const u8".to_owned(),
        TypeRef::Unit => "()".to_owned(),
        TypeRef::Named(n) => {
            if core_import.is_empty() {
                n.clone()
            } else {
                format!("{core_import}::{n}")
            }
        }
        _ => "serde_json::Value".to_owned(),
    }
}

/// A parameter the host passes as a handle, cloned out of the registry. Zero is an absent `Option`.
fn handle_binding(name: &str, core_path: &str, optional: bool, failure_return: &str) -> FfiParamBinding {
    let lookup = format!(
        "match with_handle::<{core_path}, _>({name}, Clone::clone) {{\n        \
         Ok(value) => value,\n        \
         Err(error) => {{ set_handle_error(&error); return {failure_return}; }}\n    \
         }}"
    );
    let value = if optional {
        format!("if {name} == 0 {{\n        None\n    }} else {{\n        Some({lookup})\n    }}")
    } else {
        lookup
    };
    FfiParamBinding {
        decl: format!("{name}: AlefHandle"),
        conversion: format!("    let {name} = {value};\n"),
        arg: name.to_owned(),
        pointer: false,
    }
}

/// Bind a non-callback parameter to its C-ABI form.
///
/// - `String` crosses as `*const c_char` and is rebound to an owned `String`.
/// - A fieldless enum crosses as its `i32` discriminant.
/// - A data enum crosses as a handle.
/// - A `Named` type this surface wraps crosses as a `*mut {core}::{name}` opaque pointer and is
///   reconstructed (consumed) via `Box::from_raw`.
/// - Everything else crosses by value via [`typeref_to_rust_ffi_type`].
///
/// An absent `Option` of the first four is a null pointer, `-1` or the zero handle, as for methods.
pub(super) fn ffi_param_binding(
    p: &crate::core::ir::ParamDef,
    core_import: &str,
    api: &ApiSurface,
    failure_return: &str,
) -> FfiParamBinding {
    match &p.ty {
        TypeRef::String if p.optional => FfiParamBinding {
            decl: format!("{}: *const c_char", p.name),
            conversion: format!(
                "    let {0} = if {0}.is_null() {{\n        \
                     None\n    \
                 }} else {{\n        \
                     // SAFETY: caller guarantees a valid null-terminated C string.\n        \
                     Some(unsafe {{ CStr::from_ptr({0}) }}.to_string_lossy().into_owned())\n    \
                 }};\n",
                p.name
            ),
            arg: p.name.clone(),
            pointer: false,
        },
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
        TypeRef::Named(n) if p.optional && api.enums.iter().any(|e| e.name == *n && is_fieldless(e)) => {
            FfiParamBinding {
                decl: format!("{}: i32", p.name),
                conversion: format!(
                    "    let {0} = match {0} {{\n        \
                     -1 => None,\n        \
                     discriminant => match super::{1}_from_i32_rs(discriminant) {{\n            \
                     Some(value) => Some(value),\n            \
                     None => {{\n                \
                     set_last_error(ALEF_FFI_INVALID_ARGUMENT_ERROR, \"invalid discriminant for {2}\");\n                \
                     return {failure_return};\n            \
                     }}\n        \
                     }},\n    \
                     }};\n",
                    p.name,
                    pascal_to_snake(n),
                    n
                ),
                arg: p.name.clone(),
                pointer: false,
            }
        }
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
            handle_binding(&p.name, &format!("{core_import}::{n}"), p.optional, failure_return)
        }
        TypeRef::Named(n) if let Some(data_enum) = api.enums.iter().find(|e| e.name == *n) => handle_binding(
            &p.name,
            &core_enum_path(data_enum, core_import),
            p.optional,
            failure_return,
        ),
        _ => FfiParamBinding {
            decl: format!("{}: {}", p.name, typeref_to_rust_ffi_type(&p.ty, core_import)),
            conversion: String::new(),
            arg: p.name.clone(),
            pointer: false,
        },
    }
}
