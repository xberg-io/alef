use super::{swift_type_based_default, swift_typed_default_literal};
use crate::backends::swift::gen_bindings::enums::swift_variant_case;
use crate::backends::swift::gen_bindings::zero_arg_default::zero_arg_named_default;
use crate::core::ir::{DefaultValue, FieldDef, TypeDef, TypeRef};
use std::collections::{HashMap, HashSet};

/// What an absent enum-typed key decodes to.
#[derive(Clone, Copy)]
pub(super) struct EnumDefaults<'a> {
    /// [`super::FirstClassClassifier::enum_default_cases`].
    pub(super) own_cases: &'a HashMap<String, String>,
    /// Whether the owner carries a container-level `#[serde(default)]`.
    pub(super) serde_container_default: bool,
    /// [`super::FirstClassClassifier::default_documents`].
    pub(super) default_documents: &'a HashMap<String, String>,
}

impl EnumDefaults<'_> {
    /// A field-level `#[serde(default)]` is the enum's own `Default`; a container-level one is
    /// the variant the owner's `impl Default` picks.
    fn fallback(self, field: &FieldDef) -> Option<String> {
        let TypeRef::Named(name) = &field.ty else {
            return None;
        };
        if field.has_bare_serde_default() {
            return self.own_cases.get(name).cloned();
        }
        // A `serde(default = "path")` value, or the owner's under a container-level default. ~keep
        match &field.typed_default {
            Some(DefaultValue::EnumVariant(variant)) if self.serde_container_default || field.default.is_some() => {
                Some(swift_variant_case(variant))
            }
            _ => None,
        }
    }

    /// Decodes a struct's `Default` from its wire form, for a type with no `Type()`.
    fn document_fallback(self, field: &FieldDef, swift_type: &str) -> Option<String> {
        let TypeRef::Named(name) = &field.ty else {
            return None;
        };
        let document = self.default_documents.get(name)?;
        let document = crate::e2e::escape::escape_swift(document);
        Some(format!(
            "try JSONDecoder().decode({swift_type}.self, from: Data(\"{document}\".utf8))"
        ))
    }
}

/// What serde gives `field` when its key is absent. This is not always what the owner's `Default`
/// holds, which is what [`FieldDef::typed_default`] records.
pub(super) fn omitted_value(owner: &TypeDef, field: &FieldDef) -> Option<DefaultValue> {
    let policy = &owner.serde_deserialization;
    if field.has_bare_serde_default() {
        if !policy.nonzero_newtype_fields.contains(&field.name) {
            return Some(DefaultValue::Empty);
        }
    } else if let Some(value) = policy.path_default_values.get(&field.name) {
        return Some(value.clone());
    }
    field.typed_default.clone()
}

pub(super) fn non_optional_fallback(
    field: &FieldDef,
    swift_type: &str,
    zero_arg_constructible_names: &HashSet<String>,
    every_field_may_be_absent: bool,
    enums: EnumDefaults<'_>,
) -> Option<String> {
    if let Some(case) = enums.fallback(field) {
        return Some(format!(".{case}"));
    }
    if !every_field_may_be_absent
        && !field.serde_skip_serializing_if
        && !field.has_bare_serde_default()
        && field.typed_default.is_none()
    {
        return None;
    }
    let default = field
        .typed_default
        .clone()
        .or_else(|| field.has_bare_serde_default().then_some(DefaultValue::Empty));
    default.as_ref().and_then(swift_typed_default_literal).or_else(|| {
        // An unresolved function or enum default cannot be replaced with the field type's zero. ~keep
        if matches!(
            default,
            Some(
                DefaultValue::FunctionCall(_)
                    | DefaultValue::PublicFunctionCall(_)
                    | DefaultValue::EnumVariant(_)
                    | DefaultValue::Unresolved(_)
                    | DefaultValue::TupleVariant(..)
                    | DefaultValue::StructVariant(..)
            )
        ) {
            return None;
        }
        zero_arg_named_default(&default, &field.ty, swift_type, zero_arg_constructible_names)
            .or_else(|| swift_type_based_default(&field.ty))
            .or_else(|| (field.has_bare_serde_default() && field.ty == TypeRef::Json).then(|| ".null".to_string()))
            .or_else(|| {
                let bare = field.has_bare_serde_default() && default == Some(DefaultValue::Empty);
                bare.then(|| enums.document_fallback(field, swift_type)).flatten()
            })
    })
}
