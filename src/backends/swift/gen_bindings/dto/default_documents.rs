//! The wire form of each struct's Rust `Default`, for an absent `#[serde(default)]` struct field
//! whose type has no zero-argument Swift initializer.

use crate::codegen::naming::{wire_field_name, wire_variant_value};
use crate::codegen::shared::binding_fields;
use crate::core::ir::{DefaultValue, EnumDef, FieldDef, PrimitiveType, TypeDef, TypeRef};
use serde_json::{Map, Value};
use std::collections::HashSet;

pub(super) struct Surface<'a> {
    pub(super) types: &'a [TypeDef],
    pub(super) enums: &'a [EnumDef],
}

impl Surface<'_> {
    /// The JSON object Rust would serialize `name`'s `Default` to, or `None` when any part of it
    /// is not recorded exactly. ~keep
    pub(super) fn document(&self, name: &str) -> Option<String> {
        self.object(name, &mut HashSet::new()).map(|value| value.to_string())
    }

    fn object<'a>(&'a self, name: &str, visiting: &mut HashSet<&'a str>) -> Option<Value> {
        let ty = self.types.iter().find(|ty| ty.name == name)?;
        let policy = &ty.serde_deserialization;
        if !ty.has_serde
            || !ty.has_default
            || ty.is_opaque
            || ty.serde_container_conversion.is_present()
            || !policy.custom_deserialize_fields.is_empty()
            || !policy.unsupported_field_attributes.is_empty()
            || !visiting.insert(&ty.name)
        {
            return None;
        }
        let mut object = Map::new();
        for field in binding_fields(&ty.fields).filter(|field| !field.serde_skip) {
            if field.serde_flatten || field.sanitized || field.serde_with.is_some() {
                return None;
            }
            let key = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                ty.serde_rename_all.as_deref(),
            );
            object.insert(key, self.field(ty, field, visiting)?);
        }
        visiting.remove(ty.name.as_str());
        Some(Value::Object(object))
    }

    fn field<'a>(&'a self, owner: &TypeDef, field: &FieldDef, visiting: &mut HashSet<&'a str>) -> Option<Value> {
        let policy = &owner.serde_deserialization;
        // A derived `Default` ignores the serde default that `typed_default` may record. ~keep
        let recorded = if policy.derived_default {
            Some(&DefaultValue::Empty)
        } else {
            field.typed_default.as_ref()
        };
        if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
            let value_type = match &field.ty {
                TypeRef::Optional(inner) => inner.as_ref(),
                ty => ty,
            };
            return match recorded {
                Some(DefaultValue::Empty) if policy.derived_default => Some(Value::Null),
                None | Some(DefaultValue::None) => Some(Value::Null),
                Some(DefaultValue::Empty) => None,
                Some(value) => self.literal(value, value_type),
            };
        }
        match recorded? {
            DefaultValue::Empty if policy.nonzero_newtype_fields.contains(&field.name) => None,
            DefaultValue::Empty => self.zero(&field.ty, visiting),
            value => self.literal(value, &field.ty),
        }
    }

    fn zero<'a>(&'a self, ty: &TypeRef, visiting: &mut HashSet<&'a str>) -> Option<Value> {
        match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => Some(Value::from(false)),
            TypeRef::Primitive(_) => Some(Value::from(0)),
            TypeRef::String => Some(Value::from("")),
            TypeRef::Vec(_) => Some(Value::Array(Vec::new())),
            TypeRef::Map(_, _) => Some(Value::Object(Map::new())),
            TypeRef::Json => Some(Value::Null),
            TypeRef::Named(name) => match self.enums.iter().find(|en| &en.name == name) {
                Some(en) if en.has_default => {
                    let variant = en.variants.iter().find(|variant| variant.is_default)?;
                    self.unit_variant(en, &variant.name)
                }
                Some(_) => None,
                None => self.object(name, visiting),
            },
            _ => None,
        }
    }

    fn literal(&self, value: &DefaultValue, ty: &TypeRef) -> Option<Value> {
        match (value, ty) {
            (DefaultValue::BoolLiteral(value), _) => Some(Value::from(*value)),
            (DefaultValue::IntLiteral(value), _) => Some(Value::from(*value)),
            (DefaultValue::FloatLiteral(value), _) => serde_json::Number::from_f64(*value).map(Value::Number),
            (DefaultValue::StringLiteral(value), TypeRef::String) => Some(Value::from(value.as_str())),
            (DefaultValue::ListLiteral(items), TypeRef::Vec(inner)) => items
                .iter()
                .map(|item| self.literal(item, inner))
                .collect::<Option<Vec<_>>>()
                .map(Value::Array),
            (DefaultValue::EnumVariant(variant), TypeRef::Named(name)) => {
                let en = self.enums.iter().find(|en| &en.name == name)?;
                self.unit_variant(en, variant)
            }
            _ => None,
        }
    }

    fn unit_variant(&self, en: &EnumDef, name: &str) -> Option<Value> {
        let variant = en.variants.iter().find(|variant| variant.name == name)?;
        let unit = en.has_serde
            && en.serde_tag.is_none()
            && !en.serde_untagged
            && variant.fields.is_empty()
            && !variant.originally_had_data_fields;
        unit.then(|| {
            Value::from(wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            ))
        })
    }
}
