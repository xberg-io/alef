use crate::codegen::shared::binding_fields;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, TypeDef, TypeRef};

use super::constructor_defaults;

/// The Zig spelling of `value` for `field`.
///
/// A struct's `Default` is `.{}` only when every member of the Zig struct has a default equal to
/// what that `Default` gives it. `seen` holds the structs being compared, to end a cycle. ~keep
pub(super) fn literal(
    field: &FieldDef,
    value: &DefaultValue,
    api: &ApiSurface,
    seen: &mut Vec<String>,
) -> Option<String> {
    if let (TypeRef::Named(name), DefaultValue::Empty) = (&field.ty, value)
        && let Some(target) = api.types.iter().find(|typ| {
            let same_path = field.type_rust_path.as_ref().is_none_or(|path| *path == typ.rust_path);
            typ.name == *name && same_path
        })
    {
        if seen.contains(name) {
            return None;
        }
        seen.push(name.clone());
        let matches = matches_rust_default(target, api, seen);
        seen.pop();
        return matches.then(|| ".{}".to_string());
    }
    constructor_defaults::render(&field.ty, value, &api.enums)
}

fn matches_rust_default(typ: &TypeDef, api: &ApiSurface, seen: &mut Vec<String>) -> bool {
    typ.has_default
        && typ.has_serde
        && !typ.is_opaque
        && binding_fields(&typ.fields).all(|field| {
            rust_default(typ, field, api, seen)
                .is_some_and(|rust| super::types::zig_default(typ, field, api, seen) == Ok(Some(rust)))
        })
        && typ
            .fields
            .iter()
            .filter(|field| field.binding_excluded)
            .all(|field| serde_fills_as_default(typ, field, derived_value(typ, field)))
        && typ.private_fields.iter().all(|field| {
            // Only a derived `Default` says what a private field holds. ~keep
            let value = typ
                .serde_deserialization
                .derived_default
                .then_some(&DefaultValue::Empty);
            serde_fills_as_default(typ, field, value)
        })
}

/// What the struct's `Default` gives the field, when alef knows it. A derived `Default` never calls
/// the field's serde function. ~keep
fn derived_value<'a>(owner: &TypeDef, field: &'a FieldDef) -> Option<&'a DefaultValue> {
    if owner.serde_deserialization.derived_default && is_path_default(field) {
        Some(&DefaultValue::Empty)
    } else {
        field.typed_default.as_ref()
    }
}

fn is_path_default(field: &FieldDef) -> bool {
    field.default.is_some() && !field.has_bare_serde_default()
}

/// Whether serde gives a field Zig does not send the value `Default` gives it, `value`.
fn serde_fills_as_default(owner: &TypeDef, field: &FieldDef, value: Option<&DefaultValue>) -> bool {
    // A container default takes the field from `Default` itself. ~keep
    if owner.serde_container_default && field.default.is_none() {
        return true;
    }
    let Some(value) = value else {
        return false;
    };
    let policy = &owner.serde_deserialization;
    let serde_path = is_path_default(field).then(|| policy.path_default_values.get(&field.name));
    // `None` is not `Some` of a zero, and an `Empty` that is not a derived `Default` may be either. ~keep
    if field.optional {
        let default_is_none = *value == DefaultValue::None || (policy.derived_default && *value == DefaultValue::Empty);
        return match serde_path {
            None => default_is_none,
            Some(Some(DefaultValue::None)) => default_is_none,
            Some(serde) => *value != DefaultValue::Empty && serde == Some(value),
        };
    }
    let type_zero = is_type_zero(value) && !policy.nonzero_newtype_fields.contains(&field.name);
    if let Some(serde) = serde_path {
        return serde.is_some_and(|serde| serde == value || (is_type_zero(serde) && type_zero));
    }
    (field.has_bare_serde_default() || field.serde_skip) && (*value == DefaultValue::Empty || type_zero)
}

fn is_type_zero(value: &DefaultValue) -> bool {
    match value {
        DefaultValue::Empty | DefaultValue::None | DefaultValue::BoolLiteral(false) | DefaultValue::IntLiteral(0) => {
            true
        }
        DefaultValue::StringLiteral(value) => value.is_empty(),
        DefaultValue::FloatLiteral(value) => *value == 0.0,
        DefaultValue::ListLiteral(items) => items.is_empty(),
        _ => false,
    }
}

/// What the struct's `Default` gives a member of the Zig struct, as Zig spells it.
fn rust_default(owner: &TypeDef, field: &FieldDef, api: &ApiSurface, seen: &mut Vec<String>) -> Option<String> {
    let value = derived_value(owner, field)?;
    let policy = &owner.serde_deserialization;
    if field.optional {
        // `Some(Default::default())` folds to `Empty` too, so only a derived `Empty` is `None`. ~keep
        match value {
            DefaultValue::None => return Some("null".to_string()),
            DefaultValue::Empty => return policy.derived_default.then(|| "null".to_string()),
            _ => {}
        }
    }
    if field.sanitized || (*value == DefaultValue::Empty && policy.nonzero_newtype_fields.contains(&field.name)) {
        return None;
    }
    literal(field, value, api, seen)
}
