//! The JSON a stub hands to a bridge that decodes its return value with serde.
//!
//! An authored value passes through; an unauthored method gets a default only where the shape
//! alone makes one certain. ~keep

use serde_json::Value;

use crate::core::ir::{EnumDef, MethodDef, PrimitiveType, TypeDef, TypeRef};
use crate::e2e::fixture::Fixture;

/// The wire value of the stub's `method`, or why the fixture has to author one.
pub(crate) fn value(
    fixture: &Fixture,
    method: &MethodDef,
    types: &[TypeDef],
    enums: &[EnumDef],
) -> Result<Value, String> {
    let value = match super::authored(fixture, &method.name) {
        Some(authored) => Some(with_serde_durations(authored, &method.return_type)),
        None => trivial_default(&method.return_type, types, enums),
    };
    value.ok_or_else(|| {
        let reason = format!(
            "author input.backend.{}: its return type has no trivial default",
            method.name
        );
        tracing::warn!(fixture = %fixture.id, "trait-bridge stub: {reason}");
        reason
    })
}

/// A default that needs no knowledge of serde beyond the type's shape: a scalar, an empty
/// collection, an absent option, the first fieldless variant of an externally tagged enum, or
/// `{}` for a struct that requires no field.
pub(crate) fn trivial_default(ty: &TypeRef, types: &[TypeDef], enums: &[EnumDef]) -> Option<Value> {
    Some(match ty {
        TypeRef::Unit | TypeRef::Optional(_) | TypeRef::Json => Value::Null,
        TypeRef::String | TypeRef::Path => Value::String(String::new()),
        TypeRef::Char => Value::String("a".to_string()),
        TypeRef::Primitive(PrimitiveType::Bool) => Value::Bool(false),
        TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => Value::from(0.0),
        // Not zero: a backend's counts and dimensions are validated as positive.
        TypeRef::Primitive(_) => Value::from(1),
        TypeRef::Duration => serde_json::json!({ "secs": 0, "nanos": 0 }),
        TypeRef::Vec(_) | TypeRef::Bytes => Value::Array(Vec::new()),
        TypeRef::Map(..) => Value::Object(Default::default()),
        TypeRef::Named(name) => return named_default(name, types, enums),
    })
}

fn named_default(name: &str, types: &[TypeDef], enums: &[EnumDef]) -> Option<Value> {
    if let Some(definition) = enums.iter().find(|definition| definition.name == name) {
        if definition.serde_tag.is_some() || definition.serde_untagged {
            return None;
        }
        let variant = definition.variants.iter().find(|variant| variant.fields.is_empty())?;
        return Some(Value::String(crate::codegen::naming::wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            definition.serde_rename_all.as_deref(),
        )));
    }
    let definition = types.iter().find(|definition| definition.name == name)?;
    let requires_nothing = definition.serde_container_default
        || definition.fields.iter().all(|field| {
            field.binding_excluded
                || field.optional
                || matches!(field.ty, TypeRef::Optional(_))
                || field.default.is_some()
                || field.serde_skip
        });
    requires_nothing.then(|| Value::Object(Default::default()))
}

/// An authored duration may count milliseconds; serde reads `{secs, nanos}`.
fn with_serde_durations(value: &Value, ty: &TypeRef) -> Value {
    match ty {
        TypeRef::Duration => value.as_u64().map_or_else(
            || value.clone(),
            |millis| serde_json::json!({ "secs": millis / 1_000, "nanos": millis % 1_000 * 1_000_000 }),
        ),
        TypeRef::Optional(inner) => with_serde_durations(value, inner),
        TypeRef::Vec(inner) => value.as_array().map_or_else(
            || value.clone(),
            |items| Value::Array(items.iter().map(|item| with_serde_durations(item, inner)).collect()),
        ),
        _ => value.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{trivial_default, value};
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, MethodDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    fn named(name: &str) -> TypeRef {
        TypeRef::Named(name.to_string())
    }

    fn document(name: &str, serde_container_default: bool) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            serde_container_default,
            fields: vec![FieldDef {
                name: "content".to_string(),
                ty: TypeRef::String,
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        }
    }

    #[test]
    fn only_a_struct_that_requires_nothing_has_a_default() {
        let types = [document("Strict", false), document("Lenient", true)];
        assert_eq!(trivial_default(&named("Strict"), &types, &[]), None);
        assert_eq!(
            trivial_default(&named("Lenient"), &types, &[]),
            Some(serde_json::json!({}))
        );
        assert_eq!(trivial_default(&named("Unknown"), &types, &[]), None);
    }

    #[test]
    fn only_an_externally_tagged_fieldless_variant_is_an_enum_default() {
        let definition = |name: &str, serde_tag: Option<&str>| EnumDef {
            name: name.to_string(),
            serde_tag: serde_tag.map(str::to_string),
            variants: vec![EnumVariant {
                name: "Slow".to_string(),
                ..EnumVariant::default()
            }],
            ..EnumDef::default()
        };
        let enums = [definition("Plain", None), definition("Tagged", Some("kind"))];
        assert_eq!(
            trivial_default(&named("Plain"), &[], &enums),
            Some(serde_json::json!("Slow"))
        );
        assert_eq!(trivial_default(&named("Tagged"), &[], &enums), None);
    }

    #[test]
    fn an_authored_value_wins_and_a_missing_one_names_the_input_field() {
        let fixture: Fixture =
            serde_json::from_str(r#"{"id":"one","description":"one","input":{"backend":{"wait":1500}}}"#)
                .expect("fixture");
        let method = |name: &str, return_type: TypeRef| MethodDef {
            name: name.to_string(),
            return_type,
            ..MethodDef::default()
        };
        assert_eq!(
            value(&fixture, &method("wait", TypeRef::Duration), &[], &[]),
            Ok(serde_json::json!({ "secs": 1, "nanos": 500_000_000 }))
        );
        assert_eq!(
            value(&fixture, &method("read", named("Strict")), &[], &[]),
            Err("author input.backend.read: its return type has no trivial default".to_string())
        );
    }
}
