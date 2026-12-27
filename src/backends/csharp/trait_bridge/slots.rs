//! Managed type spellings and the native callback slot layout of trait-bridge methods.

use super::*;

/// Public re-export of [`csharp_type_visible`] for the dedicated visitor-bridge generator.
pub(crate) fn csharp_type_visible_pub(ty: &TypeRef, visible_type_names: &HashSet<&str>) -> String {
    csharp_type_visible(ty, visible_type_names)
}

/// Maps a TypeRef to its C# representation, substituting non-visible Named types with string.
/// This prevents internal types like `PrivatePayload` or `SyncExtractor` from appearing
/// in the generated trait interface signatures.
pub(super) fn csharp_type_visible(ty: &TypeRef, visible_type_names: &HashSet<&str>) -> String {
    match ty {
        TypeRef::Named(name) => {
            if visible_type_names.contains(name.as_str()) {
                csharp_type(ty).into_owned()
            } else {
                "string".to_string()
            }
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) if !visible_type_names.contains(name.as_str()) => "string?".to_string(),
            _ => {
                let inner_type = csharp_type_visible(inner, visible_type_names);
                format!("{}?", inner_type)
            }
        },
        TypeRef::Vec(inner) => {
            let inner_type = csharp_type_visible(inner, visible_type_names);
            format!("List<{}>", inner_type)
        }
        TypeRef::Map(k, v) => {
            let key_type = csharp_type_visible(k, visible_type_names);
            let val_type = csharp_type_visible(v, visible_type_names);
            format!("Dictionary<{}, {}>", key_type, val_type)
        }
        _ => csharp_type(ty).into_owned(),
    }
}

/// Maps a TypeRef to its unmanaged C# type for use in [UnmanagedFunctionPointer] delegates.
/// Managed types (arrays, classes, strings) become IntPtr; primitives remain as-is.
pub(super) fn csharp_unmanaged_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(PrimitiveType::Bool) => "int".to_string(),
        TypeRef::Primitive(_) => csharp_type(ty).to_string(),
        TypeRef::Unit | TypeRef::Duration => csharp_type(ty).to_string(),
        _ => "IntPtr".to_string(),
    }
}

/// Mirror `ffi::trait_bridge::c_return_convention`'s out_result slot.
pub(super) fn csharp_slot_out_result(ty: &TypeRef) -> bool {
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

/// Mirror `ffi::trait_bridge::c_return_convention`'s out_error slot.
pub(super) fn csharp_slot_out_error(ty: &TypeRef, has_error: bool) -> bool {
    has_error
        || matches!(
            ty,
            TypeRef::Named(_) | TypeRef::Vec(_) | TypeRef::Map(_, _) | TypeRef::String | TypeRef::Json
        )
}

/// The native return type of an infallible method whose value travels as the callback's return.
/// `None` for returns that use `outResult` or have no value channel.
pub(super) fn csharp_direct_return_type(ty: &TypeRef, has_error: bool) -> Option<&'static str> {
    if has_error {
        return None;
    }
    match ty {
        TypeRef::Unit => Some("int"),
        TypeRef::Primitive(p) => Some(csharp_direct_primitive_type(p)),
        TypeRef::Duration => Some("ulong"),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Primitive(p) => Some(csharp_direct_primitive_type(p)),
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn csharp_direct_primitive_type(p: &PrimitiveType) -> &'static str {
    match p {
        PrimitiveType::I8 => "sbyte",
        PrimitiveType::I16 => "short",
        PrimitiveType::I32 => "int",
        PrimitiveType::I64 => "long",
        PrimitiveType::U8 => "byte",
        PrimitiveType::U16 => "ushort",
        PrimitiveType::U32 => "uint",
        PrimitiveType::U64 => "ulong",
        PrimitiveType::Usize => "ulong",
        PrimitiveType::Isize => "long",
        PrimitiveType::F32 => "float",
        PrimitiveType::F64 => "double",
        PrimitiveType::Bool => "int",
    }
}
