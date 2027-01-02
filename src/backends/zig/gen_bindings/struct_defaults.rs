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
}

/// What the struct's `Default` gives the field, as Zig spells it.
fn rust_default(owner: &TypeDef, field: &FieldDef, api: &ApiSurface, seen: &mut Vec<String>) -> Option<String> {
    let policy = &owner.serde_deserialization;
    // A derived `Default` never calls the field's serde function. ~keep
    let value = if policy.derived_default_path_fields.contains(&field.name) {
        &DefaultValue::Empty
    } else {
        field.typed_default.as_ref()?
    };
    if field.optional && matches!(value, DefaultValue::Empty | DefaultValue::None) {
        return Some("null".to_string());
    }
    if field.sanitized || (*value == DefaultValue::Empty && policy.nonzero_newtype_fields.contains(&field.name)) {
        return None;
    }
    literal(field, value, api, seen)
}
