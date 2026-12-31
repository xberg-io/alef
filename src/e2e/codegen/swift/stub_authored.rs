//! The Swift expression for a fixture-authored stub return value.

use serde_json::Value;

use crate::core::ir::TypeRef;
use crate::e2e::escape::escape_swift;

/// `value` as an expression of `swift_type`, the type the bridge protocol declares for `ty`.
/// Structs, enums and maps cross the bridge as JSON text, so an authored one is that text.
/// `None` when Swift has no literal for the value.
pub(super) fn expression(value: &Value, ty: &TypeRef, swift_type: &str) -> Option<String> {
    let bare = swift_type.trim_end_matches('?');
    if value.is_null() && bare != swift_type {
        return Some("nil".to_string());
    }
    let ty = match ty {
        TypeRef::Optional(inner) => inner,
        other => other,
    };
    let quoted = |text: &str| format!("\"{}\"", escape_swift(text));
    let integer = value.is_i64() || value.is_u64();
    Some(match bare {
        "String" => match (ty, value.as_str()) {
            (TypeRef::String | TypeRef::Char | TypeRef::Path, Some(text)) => quoted(text),
            (TypeRef::String | TypeRef::Char | TypeRef::Path, None) => return None,
            _ => quoted(&value.to_string()),
        },
        "Character" => quoted(value.as_str().filter(|text| text.chars().count() == 1)?),
        "URL" => format!("URL(fileURLWithPath: {})", quoted(value.as_str()?)),
        "Data" => match value.as_str() {
            Some(text) => format!("Data({}.utf8)", quoted(text)),
            None if value
                .as_array()?
                .iter()
                .all(|byte| byte.as_u64().is_some_and(|b| b < 256)) =>
            {
                format!("Data({value})")
            }
            None => return None,
        },
        "Bool" if value.is_boolean() => value.to_string(),
        "Float" | "Double" | "TimeInterval" if value.is_number() => value.to_string(),
        "Int" | "Int8" | "Int16" | "Int32" | "Int64" | "UInt" | "UInt8" | "UInt16" | "UInt32" | "UInt64" if integer => {
            value.to_string()
        }
        _ => {
            let item_type = bare.strip_prefix('[')?.strip_suffix(']')?;
            let TypeRef::Vec(item) = ty else {
                return None;
            };
            let items: Option<Vec<String>> = value
                .as_array()?
                .iter()
                .map(|element| expression(element, item, item_type))
                .collect();
            format!("[{}]", items?.join(", "))
        }
    })
}
