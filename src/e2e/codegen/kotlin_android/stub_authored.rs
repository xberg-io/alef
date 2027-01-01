//! The Kotlin expression for a fixture-authored stub return value.

use serde_json::Value;

use crate::core::ir::TypeRef;
use crate::e2e::escape::escape_kotlin;

/// `value` as an expression of `kotlin_type`, the type the interface declares for `ty`. A scalar
/// is a literal; anything else is read by Jackson under the binding's snake-case wire names.
pub(super) fn expression(value: &Value, ty: &TypeRef, kotlin_type: &str) -> String {
    let bare = kotlin_type.trim_end_matches('?');
    if value.is_null() && bare != kotlin_type {
        return "null".to_string();
    }
    if bare == "String" {
        // A type the binding does not expose crosses as its JSON text.
        let text = match value.as_str() {
            Some(text) if !holds_named(ty) => text.to_string(),
            _ => value.to_string(),
        };
        return format!("\"{}\"", escape_kotlin(&text));
    }
    let integer = value.is_i64() || value.is_u64();
    match bare {
        "Boolean" if value.is_boolean() => value.to_string(),
        "Int" | "Short" | "Byte" if integer => value.to_string(),
        "Long" if integer => format!("{value}L"),
        "Float" if value.is_number() => format!("{value}f"),
        "Double" if value.is_f64() => value.to_string(),
        "Double" if integer => format!("{value}.0"),
        _ => format!(
            "com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()\
             .registerModule(com.fasterxml.jackson.datatype.jdk8.Jdk8Module())\
             .setPropertyNamingStrategy(com.fasterxml.jackson.databind.PropertyNamingStrategies.SNAKE_CASE)\
             .readValue(\"{}\", object : com.fasterxml.jackson.core.type.TypeReference<{kotlin_type}>() {{}})",
            escape_kotlin(&value.to_string())
        ),
    }
}

fn holds_named(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) | TypeRef::Json => true,
        TypeRef::Optional(inner) => holds_named(inner),
        _ => false,
    }
}
