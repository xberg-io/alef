//! The `{"ok": ...}` envelope a fallible adapter method returns to Rust.

use std::collections::HashSet;

use crate::backends::swift::gen_rust_crate::trait_bridge::trait_type_is_single_json_blob;
use crate::core::ir::TypeRef;

/// The Swift expression that wraps `result`, the value of a method returning `ty`.
pub(super) fn ok_expression(ty: &TypeRef, exclude_types: &HashSet<String>) -> String {
    match ty {
        TypeRef::Unit => "marshal_ok_result(Empty())".to_string(),
        TypeRef::String => "marshal_ok_result(String(result))".to_string(),
        TypeRef::Primitive(_) => "marshal_ok_result(result)".to_string(),
        TypeRef::Vec(inner) if matches!(**inner, TypeRef::String) => {
            "marshal_ok_result(result.map { String($0) })".to_string()
        }
        other => format!("marshal_ok_json({})", json_text(other, "result", exclude_types, 0)),
    }
}

/// The Swift expression for the JSON that serde reads as `ty`, given `value` of the type the
/// protocol declares for it. A struct, enum or map is JSON text there already.
fn json_text(ty: &TypeRef, value: &str, exclude_types: &HashSet<String>, depth: usize) -> String {
    let item = format!("item{depth}");
    match ty {
        TypeRef::Json | TypeRef::Map(..) => value.to_string(),
        TypeRef::Named(name) if exclude_types.contains(name) => value.to_string(),
        TypeRef::Named(_) | TypeRef::String | TypeRef::Primitive(_) | TypeRef::Unit => {
            format!("try marshal_json({value})")
        }
        TypeRef::Char => format!("try marshal_json(String({value}))"),
        // `Data` encodes as base64 and `URL` as an absolute string, neither of which serde reads.
        TypeRef::Bytes => format!("try marshal_json([UInt8]({value}))"),
        TypeRef::Path => format!("try marshal_json({value}.path)"),
        TypeRef::Duration => format!("marshal_duration({value})"),
        TypeRef::Optional(_) if trait_type_is_single_json_blob(ty, |name| exclude_types.contains(name)) => {
            format!("({value} ?? \"null\")")
        }
        TypeRef::Optional(inner) => {
            let inner = json_text(inner, &item, exclude_types, depth + 1);
            let throws = if inner.contains("try ") { "try " } else { "" };
            format!("({throws}{value}.map {{ {item} in {inner} }} ?? \"null\")")
        }
        TypeRef::Vec(inner) => {
            let inner = json_text(inner, &item, exclude_types, depth + 1);
            let throws = if inner.contains("try ") { "try " } else { "" };
            format!("\"[\" + ({throws}{value}.map {{ {item} in {inner} }}).joined(separator: \",\") + \"]\"")
        }
    }
}
