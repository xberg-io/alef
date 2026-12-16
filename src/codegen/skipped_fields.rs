//! Carry the value of a binding-skipped public field through mirroring bindings.
//!
//! A public core field marked `#[cfg_attr(alef, alef(skip))]` or `#[doc(hidden)]` stays off the
//! binding surface, but rebuilding the core struct from a binding previously filled that field
//! with `Default::default()`, losing its value on every core -> binding -> core round trip
//! (alef#1127). The generated binding struct now keeps a private, non-exported copy of the
//! binding-side value, filled by `From<core>` and written back by `From<binding>`.

use crate::codegen::type_mapper::{TypeMapper, map_binding_type};
use crate::core::ir::{FieldDef, TypeDef, TypeRef};

/// Explicit user-facing skips whose value is carried through the binding type.
///
/// Other `binding_excluded` reasons (a global field exclusion, an unrepresentable trait object,
/// a transparent-string carrier) keep their previous defaulting behavior.
#[must_use]
pub fn is_carried_skipped_field(field: &FieldDef) -> bool {
    field.binding_excluded
        && !field.sanitized
        && field.cfg.is_none()
        && matches!(
            field.binding_exclusion_reason.as_deref(),
            Some("alef(skip)" | "doc(hidden)")
        )
}

/// The carried skipped fields of `typ`. A single-field tuple newtype has no mirror struct to hold
/// private storage, so it is left unchanged.
pub fn carried_skipped_fields(typ: &TypeDef) -> impl Iterator<Item = &FieldDef> {
    let is_newtype = typ.fields.len() == 1 && typ.fields[0].name == "_0";
    typ.fields
        .iter()
        .filter(move |field| !is_newtype && is_carried_skipped_field(field))
}

/// The private binding-struct field that stores a skipped field's binding-side value.
#[must_use]
pub fn carried_field_name(field_name: &str) -> String {
    format!("__alef_carried_{field_name}")
}

/// The binding-side type of a skipped field, without any owner-level optionalization policy.
///
/// The storage field wraps this in an additional `Option` so an unset binding (deserialize,
/// `Default`, constructor) can fall back to the core type's own default value.
#[must_use]
pub fn carried_binding_type(field: &FieldDef, mapper: &dyn TypeMapper, bytes_type_override: Option<&str>) -> String {
    let mapped = map_binding_type(&field.ty, mapper, bytes_type_override);
    if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
        mapper.optional(&mapped)
    } else {
        mapped
    }
}
