//! C# struct-field type resolution for object-initializer values.
//!
//! Split out of `setup.rs`, which sits at the file-size ratchet's frozen ceiling
//! (`tests/file_size_baseline.txt`) and may not grow further — see the `file-modularization`
//! rule. Behavior is unchanged from the block this replaces, re-exported back to `setup.rs`
//! through `values::` so every existing call site (`csharp_object_initializer`) keeps calling
//! these by their bare names.

use crate::backends::csharp::type_map::csharp_type_for_dto_field;
use crate::codegen::naming::csharp_type_name;
use crate::core::ir::{PrimitiveType, TypeRef};
use crate::e2e::codegen::scalar_element::{ScalarElement, scalar_element};
use crate::e2e::escape::escape_csharp;

use super::{ByteWire, json_to_csharp, render_collection_literal};

/// The C# spelling of a numeric or boolean element hint (`backends::csharp::type_map`). Strings
/// and `f32` keep their own arms in [`json_array_to_csharp_list`].
pub(crate) fn csharp_scalar_type(element_type: &str) -> Option<&'static str> {
    Some(match scalar_element(element_type)? {
        ScalarElement::Bool => "bool",
        ScalarElement::I8 => "sbyte",
        ScalarElement::U8 => "byte",
        ScalarElement::I16 => "short",
        ScalarElement::U16 => "ushort",
        ScalarElement::I32 => "int",
        ScalarElement::U32 => "uint",
        ScalarElement::I64 => "long",
        ScalarElement::U64 => "ulong",
        ScalarElement::F64 => "double",
        ScalarElement::F32 => "float",
        ScalarElement::String => return None,
    })
}

/// Convert a JSON array to a typed C# `List<T>` (or, for `"u8"`, `byte[]`) expression.
///
/// Mapping from `ArgMapping::element_type`:
/// - `None` or any string type → `List<string>`
/// - `"f32"` → `List<float>` with `(float)` casts
/// - `"u8"` → `byte[]`, from a fixture value of raw byte numbers (`resolve_csharp_field_element_type_from_struct`'s
///   `Bytes` arm feeds this for a `Vec<u8>` struct field; `new byte[] { }` is valid C# even when
///   empty, unlike the implicitly-typed `new[] { }` `json_to_csharp` would otherwise emit)
/// - `"(String, String)"` → `List<List<string>>` for key-value pair arrays
pub(crate) fn json_array_to_csharp_list(arr: &[serde_json::Value], element_type: Option<&str>) -> String {
    match element_type {
        Some(hint) if scalar_element(hint) == Some(ScalarElement::F32) => {
            let items: Vec<String> = arr.iter().map(|v| format!("(float){}", json_to_csharp(v))).collect();
            render_collection_literal("new List<float>()", items)
        }
        Some("u8") => {
            let items: Vec<String> = arr
                .iter()
                .map(|v| v.as_u64().map(|n| n.to_string()).unwrap_or_else(|| json_to_csharp(v)))
                .collect();
            render_collection_literal("new byte[]", items)
        }
        Some(et) if csharp_scalar_type(et).is_some() => {
            let items: Vec<String> = arr.iter().map(json_to_csharp).collect();
            let csharp_type = csharp_scalar_type(et).unwrap_or_default();
            render_collection_literal(&format!("new List<{csharp_type}>()"), items)
        }
        Some("(String, String)") => {
            let items: Vec<String> = arr
                .iter()
                .map(|v| {
                    let strs: Vec<String> = v
                        .as_array()
                        .map_or_else(Vec::new, |a| a.iter().map(json_to_csharp).collect());
                    render_collection_literal("new List<string>()", strs)
                })
                .collect();
            render_collection_literal("new List<List<string>>()", items)
        }
        Some(et) if et != "f32" && et != "u8" && et != "(String, String)" && et != "string" => {
            // Class/record types: deserialize each element from JSON
            let items: Vec<String> = arr
                .iter()
                .map(|v| {
                    let json_str = serde_json::to_string(v).unwrap_or_default();
                    let escaped = escape_csharp(&json_str);
                    format!("JsonSerializer.Deserialize<{et}>(\"{escaped}\", ConfigOptions)!")
                })
                .collect();
            render_collection_literal(&format!("new List<{et}>()"), items)
        }
        _ => {
            let items: Vec<String> = arr.iter().map(json_to_csharp).collect();
            render_collection_literal("new List<string>()", items)
        }
    }
}

/// Resolve the actual C# field type from a struct definition in type_defs.
///
/// Given a struct name and a field key (in snake_case), looks up the struct in type_defs
/// and returns the C# type name of that field. For sealed unions (discriminated unions),
/// returns the correct variant type (e.g., RerankerModelType for RerankerConfig.model).
pub(crate) fn resolve_csharp_field_type_from_struct(
    struct_name: &str,
    field_key: &str,
    type_defs: &[crate::core::ir::TypeDef],
) -> Option<String> {
    // Find the struct definition
    let struct_def = type_defs.iter().find(|td| td.name == struct_name)?;

    // field_key is snake_case from fixture JSON and matches Rust field names
    let field_name = field_key;

    // Find the field in the struct
    let field = struct_def.fields.iter().find(|f| f.name == field_name)?;

    // Extract type name from TypeRef
    match &field.ty {
        crate::core::ir::TypeRef::Named(name) => Some(name.clone()),
        crate::core::ir::TypeRef::Json => Some("JsonElement".to_string()),
        crate::core::ir::TypeRef::Optional(inner) => match inner.as_ref() {
            crate::core::ir::TypeRef::Named(name) => Some(name.clone()),
            crate::core::ir::TypeRef::Json => Some("JsonElement".to_string()),
            _ => None,
        },
        _ => None,
    }
}

/// Render a JSON array or object as the C# collection the binding declares for `ty`, at any depth.
///
/// `None` when `ty` is not a collection (after unwrapping `Option`) or `value` does not have the
/// matching JSON shape, so the caller keeps its own lowering. `ElementType` hint strings cannot
/// carry nesting or primitives, which is why struct fields are rendered from the `TypeRef`. ~keep
pub(crate) fn render_typed_collection(value: &serde_json::Value, ty: &TypeRef, wire: ByteWire<'_>) -> Option<String> {
    let ty = match ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    match (ty, value) {
        (TypeRef::Bytes, serde_json::Value::Array(items)) => Some(json_array_to_csharp_list(items, Some("u8"))),
        (TypeRef::Vec(inner), serde_json::Value::Array(items)) => {
            let items = items.iter().map(|item| render_element(item, inner, wire)).collect();
            let prefix = format!("new {}()", csharp_type_for_dto_field(ty));
            Some(render_collection_literal(&prefix, items))
        }
        (TypeRef::Map(_, inner), serde_json::Value::Object(entries)) => {
            let items = entries
                .iter()
                .map(|(key, item)| format!("[\"{}\"] = {}", escape_csharp(key), render_element(item, inner, wire)))
                .collect();
            let prefix = format!("new {}()", csharp_type_for_dto_field(ty));
            Some(render_collection_literal(&prefix, items))
        }
        _ => None,
    }
}

fn render_element(value: &serde_json::Value, ty: &TypeRef, wire: ByteWire<'_>) -> String {
    if value.is_null() {
        return "null".to_string();
    }
    if let Some(collection) = render_typed_collection(value, ty, wire) {
        return collection;
    }
    match ty {
        TypeRef::Optional(inner) => render_element(value, inner, wire),
        TypeRef::Primitive(PrimitiveType::F32) => format!("(float){}", json_to_csharp(value)),
        TypeRef::Named(name) => deserialize_expression(&wire.named(value, name), &csharp_type_name(name)),
        TypeRef::Json => deserialize_expression(value, "JsonElement"),
        _ => json_to_csharp(value),
    }
}

fn deserialize_expression(value: &serde_json::Value, csharp_type: &str) -> String {
    let json = serde_json::to_string(value).unwrap_or_default();
    format!(
        "JsonSerializer.Deserialize<{csharp_type}>(\"{}\", ConfigOptions)!",
        escape_csharp(&json)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression for CS0029: an empty `Vec<u8>` struct field, optional or not, is a `byte[]`.
    #[test]
    fn a_bytes_field_renders_a_byte_array() {
        let wire = ByteWire {
            type_defs: &[],
            enums: &[],
        };
        for ty in [TypeRef::Bytes, TypeRef::Optional(Box::new(TypeRef::Bytes))] {
            assert_eq!(
                render_typed_collection(&serde_json::json!([]), &ty, wire),
                Some("new byte[] {  }".to_string())
            );
        }
    }

    /// An empty `"u8"`-typed array must render `new byte[] { }`, a valid explicitly-typed empty
    /// array literal, and never `List<string>` -- the exact CS0029 shape this fix closes.
    #[test]
    fn an_empty_u8_array_renders_an_explicitly_typed_empty_byte_array() {
        let rendered = json_array_to_csharp_list(&[], Some("u8"));

        assert_eq!(rendered, "new byte[] {  }");
        assert!(!rendered.contains("List<string>"), "{rendered}");
    }

    /// A non-empty `"u8"` array renders each JSON number as a bare integer literal inside the
    /// `byte[]` initializer, not a `JsonSerializer.Deserialize` call (the generic named-type arm)
    /// or a quoted string (the untyped fallback arm).
    #[test]
    fn a_non_empty_u8_array_renders_byte_literals() {
        let rendered = json_array_to_csharp_list(&[serde_json::json!(111), serde_json::json!(107)], Some("u8"));

        assert_eq!(rendered, "new byte[] { 111, 107 }");
    }
}

#[cfg(test)]
mod float_element_tests {
    use super::json_array_to_csharp_list;

    #[test]
    fn every_spelling_of_a_float_element_casts_its_doubles() {
        let values = [serde_json::json!(1.5), serde_json::json!(2)];
        for hint in ["f32", "float", "Float"] {
            assert_eq!(
                json_array_to_csharp_list(&values, Some(hint)),
                "new List<float>() { (float)1.5d, (float)2 }",
                "{hint}"
            );
        }
    }
}
