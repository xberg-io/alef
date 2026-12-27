//! Managed type spellings and the native callback slot layout of trait-bridge methods.

use super::{DirectReturn, DirectWrap};
use crate::backends::java::type_map::java_type;
use crate::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeRef};
use std::collections::HashSet;

/// Map a `TypeRef` to its Java representation, substituting `String` for any
/// `Named` type that is not in the set of visible (i.e. generated) types,
/// OR that is in the excluded types set.
///
/// This prevents internal/excluded types like `InternalDocument` from leaking
/// into public trait interface signatures and Panama upcall bridge methods.
/// Excluded types are JSON-serialised over the FFI boundary as `String`.
pub(super) fn java_type_visible(
    ty: &TypeRef,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
) -> String {
    match ty {
        TypeRef::Named(name) => {
            if !visible_type_names.contains(name.as_str()) || excluded_types.contains(name) {
                "String".to_string()
            } else {
                java_type(ty).into_owned()
            }
        }
        // Boxed, so an absent value can be `null`.
        TypeRef::Optional(inner) => java_type_visible_boxed(inner, visible_type_names, excluded_types),
        TypeRef::Vec(inner) => format!(
            "List<{}>",
            java_type_visible_boxed(inner, visible_type_names, excluded_types)
        ),
        TypeRef::Map(k, v) => format!(
            "Map<{}, {}>",
            java_type_visible_boxed(k, visible_type_names, excluded_types),
            java_type_visible_boxed(v, visible_type_names, excluded_types)
        ),
        _ => java_type(ty).into_owned(),
    }
}

/// Boxed variant of `java_type_visible` for use inside `List<...>` / `Map<...>`
/// generics. Substitutes excluded Named types with `String` (already boxed).
pub(super) fn java_type_visible_boxed(
    ty: &TypeRef,
    visible_type_names: &HashSet<&str>,
    excluded_types: &HashSet<String>,
) -> String {
    match ty {
        TypeRef::Named(name) => {
            if !visible_type_names.contains(name.as_str()) || excluded_types.contains(name) {
                "String".to_string()
            } else {
                crate::backends::java::type_map::java_boxed_type(ty).into_owned()
            }
        }
        TypeRef::Optional(inner) => java_type_visible_boxed(inner, visible_type_names, excluded_types),
        TypeRef::Vec(inner) => format!(
            "List<{}>",
            java_type_visible_boxed(inner, visible_type_names, excluded_types)
        ),
        TypeRef::Map(k, v) => format!(
            "Map<{}, {}>",
            java_type_visible_boxed(k, visible_type_names, excluded_types),
            java_type_visible_boxed(v, visible_type_names, excluded_types)
        ),
        _ => crate::backends::java::type_map::java_boxed_type(ty).into_owned(),
    }
}

/// Whether an infallible slot for this return type carries an `out_result`
/// pointer. Mirrors `ffi::trait_bridge::c_return_convention`'s out-param arms:
/// String/Char/Path/Json/Named/Vec/Map get `out_result`; Optional<non-primitive>
/// and Bytes fall into the catch-all arm with NO out params (a bare i32 return
/// with no value channel — such methods cannot marshal a value at all).
pub(super) fn infallible_slot_has_out_result(ty: &TypeRef) -> bool {
    matches!(
        ty,
        TypeRef::String
            | TypeRef::Char
            | TypeRef::Path
            | TypeRef::Json
            | TypeRef::Named(_)
            | TypeRef::Vec(_)
            | TypeRef::Map(_, _)
    )
}

/// Whether an infallible slot for this return type carries an `out_error`
/// pointer. Mirrors `c_return_convention`'s `needs_out_error`: only
/// Named/Vec/Map/String/Json — notably NOT Char/Path, whose infallible slots
/// have `out_result` but no `out_error`.
pub(super) fn infallible_slot_has_out_error(ty: &TypeRef) -> bool {
    matches!(
        ty,
        TypeRef::Named(_) | TypeRef::Vec(_) | TypeRef::Map(_, _) | TypeRef::String | TypeRef::Json
    )
}

/// Direct-value return shape for a type, or `None` when the method uses the
/// JSON out-param convention (String/Named/Vec/Map/Json returns).
pub(super) fn direct_return_for(ty: &TypeRef) -> Option<DirectReturn> {
    fn for_prim(p: &PrimitiveType, optional: bool) -> DirectReturn {
        match p {
            PrimitiveType::Bool => DirectReturn {
                descriptor: "ValueLayout.JAVA_LONG",
                method_type_class: "long.class",
                java_sig: "long",
                default_literal: "0L",
                wrap: if optional {
                    DirectWrap::OptionalBoolToLong
                } else {
                    DirectWrap::BoolToLong
                },
                returns_void: false,
            },
            PrimitiveType::F32 => DirectReturn {
                descriptor: "ValueLayout.JAVA_FLOAT",
                method_type_class: "float.class",
                java_sig: "float",
                default_literal: "0.0f",
                wrap: if optional {
                    DirectWrap::OptionalOrDefault
                } else {
                    DirectWrap::Plain
                },
                returns_void: false,
            },
            PrimitiveType::F64 => DirectReturn {
                descriptor: "ValueLayout.JAVA_DOUBLE",
                method_type_class: "double.class",
                java_sig: "double",
                default_literal: "0.0d",
                wrap: if optional {
                    DirectWrap::OptionalOrDefault
                } else {
                    DirectWrap::Plain
                },
                returns_void: false,
            },
            _ => DirectReturn {
                descriptor: "ValueLayout.JAVA_LONG",
                method_type_class: "long.class",
                java_sig: "long",
                default_literal: "0L",
                wrap: if optional {
                    DirectWrap::OptionalOrDefault
                } else {
                    DirectWrap::Plain
                },
                returns_void: false,
            },
        }
    }

    match ty {
        TypeRef::Unit => Some(DirectReturn {
            descriptor: "",
            method_type_class: "void.class",
            java_sig: "void",
            default_literal: "",
            wrap: DirectWrap::Plain,
            returns_void: true,
        }),
        TypeRef::Primitive(p) => Some(for_prim(p, false)),
        TypeRef::Duration => Some(DirectReturn {
            descriptor: "ValueLayout.JAVA_LONG",
            method_type_class: "long.class",
            java_sig: "long",
            default_literal: "0L",
            wrap: DirectWrap::Plain,
            returns_void: false,
        }),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Primitive(p) => Some(for_prim(p, true)),
            _ => None,
        },
        _ => None,
    }
}

/// Format unmarshal code for a single parameter without writing to a string.
///
/// `bytes_len` must be `Some(len_var)` when `ty` is `TypeRef::Bytes` — the len var
/// bounds the `reinterpret()` call so the full binary payload is readable even when
/// it contains embedded NUL bytes (fixes issue #114).
pub(super) fn format_unmarshal_param(local: &str, segment: &str, ty: &TypeRef, bytes_len: Option<&str>) -> String {
    match ty {
        TypeRef::Primitive(_) => String::new(),
        TypeRef::Bytes => {
            let len = bytes_len.unwrap_or("Long.MAX_VALUE");
            format!("byte[] {local} = {segment}.reinterpret({len}).toArray(ValueLayout.JAVA_BYTE);")
        }
        TypeRef::String => {
            format!("String {local} = {segment}.reinterpret(Long.MAX_VALUE).getString(0);")
        }
        TypeRef::Path => {
            format!(
                "java.nio.file.Path {local} = java.nio.file.Paths.get({segment}.reinterpret(Long.MAX_VALUE).getString(0));"
            )
        }
        TypeRef::Named(type_name) => {
            format!(
                "String {local}_json = {segment}.reinterpret(Long.MAX_VALUE).getString(0);\n            {type_name} {local} = JSON.readValue({local}_json, {type_name}.class);"
            )
        }
        TypeRef::Optional(_) => {
            let java_ty = java_type(ty);
            format!(
                "{java_ty} {local} = {segment}.equals(MemorySegment.NULL) ? null : JSON.readValue({segment}.reinterpret(Long.MAX_VALUE).getString(0), new com.fasterxml.jackson.core.type.TypeReference<{java_ty}>() {{ }});"
            )
        }
        TypeRef::Vec(_) | TypeRef::Map(_, _) => {
            let java_ty = java_type(ty);
            format!(
                "String {local}_json = {segment}.reinterpret(Long.MAX_VALUE).getString(0);\n            {java_ty} {local} = JSON.readValue({local}_json, new com.fasterxml.jackson.core.type.TypeReference<{java_ty}>() {{ }});"
            )
        }
        TypeRef::Json | TypeRef::Duration | TypeRef::Char | TypeRef::Unit => {
            let java_ty = java_type(ty);
            format!(
                "String {local}_json = {segment}.reinterpret(Long.MAX_VALUE).getString(0);\n            {java_ty} {local} = JSON.readValue({local}_json, {java_ty}.class);"
            )
        }
    }
}

/// Java reserves several keywords; sanitize parameter names that would clash.
pub(super) fn java_param_name(name: &str) -> String {
    match name {
        "default" | "class" | "package" | "new" | "return" | "this" | "void" | "interface" | "enum" | "switch"
        | "case" | "for" | "while" | "do" | "if" | "else" | "throw" | "throws" | "try" | "catch" | "finally"
        | "int" | "long" | "short" | "byte" | "boolean" | "float" | "double" | "char" | "synchronized" | "volatile"
        | "transient" | "abstract" | "static" | "final" | "private" | "protected" | "public" | "native"
        | "strictfp" | "extends" | "implements" | "instanceof" | "super" | "import" | "true" | "false" | "null" => {
            format!("{name}_")
        }
        _ => name.to_string(),
    }
}

/// The `&mut` parameter for which the Rust vtable passes a reply pointer. Every `Named`
/// parameter crosses that ABI as JSON, so opaque types get the slot too and leave it unwritten.
pub(super) fn native_reply_slot(method: &MethodDef) -> Option<&ParamDef> {
    crate::codegen::generators::trait_bridge::writeback_param(method, &HashSet::new())
}

/// The `&mut` DTO parameter the host writes back. It needs a native reply slot too: two `&mut`
/// parameters make the vtable's slot ambiguous, so none is passed and nothing can be written back.
pub(super) fn writeback_with_slot<'a>(method: &'a MethodDef, opaque_types: &HashSet<String>) -> Option<&'a ParamDef> {
    native_reply_slot(method)?;
    crate::codegen::generators::trait_bridge::writeback_param(method, opaque_types)
}
