//! The literal a TypeScript stub returns for an authored struct, enum, list or optional value.

use crate::core::ir::{EnumDef, TypeRef};
use crate::e2e::escape::escape_js;

/// The named type a return type is made of, which the test file has to import.
pub(super) fn named_leaf(return_type: &TypeRef) -> Option<&str> {
    match return_type {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_leaf(inner),
        _ => None,
    }
}

/// `value` as the bridge for this package decodes it, or `None` where the default stands.
///
/// NAPI decodes JS values. The WASM bridge reads JSON text, except for an enum, whose bare
/// variant name it quotes itself. `declared` is the method's annotated return type. ~keep
pub(super) fn authored_literal(
    value: &serde_json::Value,
    return_type: &TypeRef,
    declared: &str,
    enums: &[EnumDef],
    wasm_type_prefix: &str,
) -> Option<String> {
    let ty = match return_type {
        TypeRef::Optional(inner) => inner,
        TypeRef::Vec(_) | TypeRef::Named(_) => return_type,
        _ => return None,
    };
    let fits = match ty {
        TypeRef::String | TypeRef::Char | TypeRef::Path => value.is_string(),
        TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool) => value.is_boolean(),
        TypeRef::Primitive(_) => value.is_number(),
        TypeRef::Vec(_) => value.is_array(),
        TypeRef::Named(_) => !value.is_null(),
        _ => false,
    };
    if !fits {
        return None;
    }
    if named_leaf(ty).is_none() {
        return Some(value.to_string());
    }
    let bare_enum = value.is_string() && matches!(ty, TypeRef::Named(name) if enums.iter().any(|e| &e.name == name));
    let literal = if wasm_type_prefix.is_empty() || bare_enum {
        value.to_string()
    } else {
        format!("\"{}\"", escape_js(&value.to_string()))
    };
    Some(format!("{literal} as unknown as {declared}"))
}
