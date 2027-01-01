//! The C# expression for a fixture-authored stub return value.

use serde_json::Value;

use crate::core::ir::TypeRef;
use crate::e2e::escape::escape_csharp;

/// `value` as an expression of `visible_type`, the type the interface declares for `ty`. A scalar
/// is a literal; anything else is read by `System.Text.Json`, through the attributes the
/// binding's own types carry.
pub(super) fn expression(value: &Value, ty: &TypeRef, visible_type: &str) -> String {
    let bare = visible_type.trim_end_matches('?');
    if value.is_null() && bare != visible_type {
        return "null".to_string();
    }
    if bare == "string" {
        // A type the binding does not expose crosses as its JSON text.
        let text = match value.as_str() {
            Some(text) if !holds_named(ty) => text.to_string(),
            _ => value.to_string(),
        };
        return format!("\"{}\"", escape_csharp(&text));
    }
    let suffix = match bare {
        "bool" if value.is_boolean() => Some(""),
        "int" | "byte" | "sbyte" | "short" | "ushort" if value.is_i64() || value.is_u64() => Some(""),
        "uint" if value.is_u64() => Some("U"),
        "long" if value.is_i64() => Some("L"),
        "ulong" if value.is_u64() => Some("UL"),
        "float" if value.is_number() => Some("f"),
        "double" if value.is_number() => Some("d"),
        _ => None,
    };
    if let Some(suffix) = suffix {
        return format!("{value}{suffix}");
    }
    format!(
        "System.Text.Json.JsonSerializer.Deserialize<{visible_type}>(\"{}\", new System.Text.Json.JsonSerializerOptions \
         {{ Converters = {{ new System.Text.Json.Serialization.JsonStringEnumConverter(\
         System.Text.Json.JsonNamingPolicy.SnakeCaseLower) }} }})!",
        escape_csharp(&value.to_string())
    )
}

fn holds_named(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) | TypeRef::Json => true,
        TypeRef::Optional(inner) => holds_named(inner),
        _ => false,
    }
}
