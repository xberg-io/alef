//! Private mirror-struct storage for skipped fields whose value is carried (alef#1127).
//!
//! The storage is spelled with mirror and built-in types, not the core types.
//! flutter_rust_bridge resolves a type by its name, so `core::Foo` inside a mirror struct becomes
//! the distinct `crate::Foo` in `frb_generated.rs`, and `std` types such as `PathBuf` are emitted
//! there without their path.

use std::collections::HashSet;

use super::conversions::{frb_rust_type_inner, frb_widens_primitive, primitive_name};
use super::mirror_carried_storage::{LosslessStorage, has_path};
use super::mirror_conversions::collect_named_types_from_type_ref;
use crate::codegen::skipped_fields::{carried_field_name, carried_skipped_fields, is_carried_skipped_field};
use crate::core::ir::{ApiSurface, FieldDef, PrimitiveType, TypeDef, TypeRef};

/// Local the restore block binds the stored value to.
const CARRIED_VALUE: &str = "__alef_carried_value";
/// Closure parameter for one element of a stored container.
const ITEM: &str = "__alef_item";
/// Closure parameters for one entry of a stored map.
const KEY: &str = "__alef_key";
const VALUE: &str = "__alef_value";

/// `None` is "not carried" (a value built in Dart). Every `Option` layer of the core value is
/// stored as a zero-or-one element `Vec`: FRB rejects `Option<Option<T>>`, and `Some(None)` must
/// stay distinct from `None`.
pub(super) fn storage_type(field: &FieldDef) -> String {
    format!("Option<{}>", stored_type(&core_shape(field)))
}

/// Encode `field` of the core value `v` into its storage.
pub(super) fn from_core_expr(field: &FieldDef) -> String {
    // Cloned, not moved: no field may be moved out of a core struct that implements `Drop`. ~keep
    let access = format!("Clone::clone(&v.{})", field.name);
    let encoded = encode(&access, &core_shape(field), field.newtype_wrapper.as_deref()).unwrap_or(access);
    format!("Some({encoded})")
}

/// Move a carried value back into the core struct.
pub(super) fn restore_statement(field: &FieldDef) -> String {
    let carry_name = carried_field_name(&field.name);
    let decoded = decode(CARRIED_VALUE, &core_shape(field), field.newtype_wrapper.as_deref())
        .unwrap_or_else(|| CARRIED_VALUE.to_string());
    format!(
        "if let Some({CARRIED_VALUE}) = v.{carry_name} {{ __result.{} = {decoded}; }}",
        field.name
    )
}

/// The field's core type with its `optional` marker folded in as an `Optional` layer.
pub(super) fn core_shape(field: &FieldDef) -> TypeRef {
    if field.optional {
        TypeRef::Optional(Box::new(field.ty.clone()))
    } else {
        field.ty.clone()
    }
}

/// The storage keeps what the mirror representation of an ordinary field would lose: every
/// `Option` layer, sub-millisecond durations and non-UTF-8 paths.
pub(super) fn stored_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => format!("Vec<{}>", stored_type(inner)),
        TypeRef::Map(key, value) => format!("Vec<({}, {})>", stored_type(key), stored_type(value)),
        TypeRef::Duration => "Vec<u64>".to_string(),
        TypeRef::Path => "Vec<u8>".to_string(),
        _ => frb_rust_type_inner(ty),
    }
}

/// The `map` argument applying `item` to each element; a plain call is passed as the function
/// itself, which `clippy::redundant_closure` asks for.
fn mapper(item: &str) -> String {
    match item.strip_suffix(&format!("({ITEM})")) {
        Some(function) if !function.contains(['(', ' ']) => function.to_string(),
        _ => format!("|{ITEM}| {item}"),
    }
}

/// The adapter converting each `(key, value)` entry, empty when neither side changes.
fn map_entries(key: Option<String>, value: Option<String>) -> String {
    if key.is_none() && value.is_none() {
        return String::new();
    }
    let key = key.unwrap_or_else(|| KEY.to_string());
    let value = value.unwrap_or_else(|| VALUE.to_string());
    format!(".map(|({KEY}, {VALUE})| ({key}, {value}))")
}

/// Owned core value to storage value, or `None` when the two are identical.
pub(super) fn encode(expr: &str, ty: &TypeRef, newtype: Option<&str>) -> Option<String> {
    Some(match ty {
        TypeRef::Optional(inner) => match encode(ITEM, inner, newtype) {
            Some(item) => format!("{expr}.into_iter().map({}).collect::<Vec<_>>()", mapper(&item)),
            None => format!("{expr}.into_iter().collect::<Vec<_>>()"),
        },
        TypeRef::Vec(inner) => {
            let item = encode(ITEM, inner, newtype)?;
            format!("{expr}.into_iter().map({}).collect::<Vec<_>>()", mapper(&item))
        }
        TypeRef::Map(key, value) if newtype.is_none() => {
            let entries = map_entries(encode(KEY, key, None), encode(VALUE, value, None));
            format!("{expr}.into_iter(){entries}.collect::<Vec<_>>()")
        }
        _ if newtype.is_some() => super::newtype_conversions::wrapper_from_core(expr, newtype?),
        TypeRef::Duration => format!(
            "{{ let __alef_duration = {expr}; \
             vec![__alef_duration.as_secs(), u64::from(__alef_duration.subsec_nanos())] }}"
        ),
        TypeRef::Path => format!("__alef_path_into_bytes({expr})"),
        TypeRef::Named(name) => format!("{name}::from({expr})"),
        TypeRef::Char => format!("{expr}.to_string()"),
        TypeRef::Json => format!("serde_json::to_string(&{expr}).unwrap_or_default()"),
        TypeRef::Primitive(prim) if frb_widens_primitive(prim) => format!("{expr} as {}", frb_rust_type_inner(ty)),
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit | TypeRef::Map(_, _) => return None,
    })
}

/// Storage value back to the core value, or `None` when the two are identical.
pub(super) fn decode(expr: &str, ty: &TypeRef, newtype: Option<&str>) -> Option<String> {
    Some(match ty {
        TypeRef::Optional(inner) => match decode(ITEM, inner, newtype) {
            Some(item) => format!("{expr}.into_iter().map({}).next()", mapper(&item)),
            None => format!("{expr}.into_iter().next()"),
        },
        TypeRef::Vec(inner) => {
            let item = decode(ITEM, inner, newtype)?;
            format!("{expr}.into_iter().map({}).collect()", mapper(&item))
        }
        TypeRef::Map(key, value) if newtype.is_none() => {
            let entries = map_entries(decode(KEY, key, None), decode(VALUE, value, None));
            format!("{expr}.into_iter(){entries}.collect()")
        }
        _ if newtype.is_some() => super::newtype_conversions::wrapper_to_core(expr, newtype?),
        TypeRef::Duration => format!(
            "{{ let __alef_parts = {expr}; std::time::Duration::new(\
             __alef_parts.first().copied().unwrap_or_default(), \
             __alef_parts.get(1).copied().unwrap_or_default() as u32) }}"
        ),
        TypeRef::Path => format!("__alef_path_from_bytes({expr})"),
        TypeRef::Named(_) => format!("{expr}.into()"),
        TypeRef::Char => format!("{expr}.chars().next().unwrap_or_default()"),
        TypeRef::Json => format!("serde_json::from_str(&{expr}).unwrap_or_default()"),
        TypeRef::Primitive(prim @ PrimitiveType::Usize) => {
            crate::codegen::checked_int::checked_int_expr(expr, primitive_name(prim), "carried value")
        }
        TypeRef::Primitive(prim) if frb_widens_primitive(prim) => format!("{expr} as {}", primitive_name(prim)),
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit | TypeRef::Map(_, _) => return None,
    })
}

/// The path codec the carried storage calls, when any mirrored type or storage struct holds a path.
pub(super) fn path_helpers<'a>(
    mirrored: impl Iterator<Item = &'a TypeDef>,
    storage: &LosslessStorage<'_>,
) -> Option<String> {
    (storage.carries_path()
        || mirrored
            .flat_map(carried_skipped_fields)
            .any(|field| has_path(&field.ty)))
    .then(|| crate::backends::dart::template_env::render("rust_carried_path_helpers.rs.jinja", crate::alef_context! {}))
}

/// Stop carrying fields that name a type `[crates.dart] exclude_types` removes: it has no mirror
/// to store the value in.
pub(super) fn drop_unmirrored_carries(api: &mut ApiSurface, exclude_types: &HashSet<String>) {
    for typ in &mut api.types {
        for field in &mut typ.fields {
            let unmirrored = collect_named_types_from_type_ref(&field.ty)
                .iter()
                .any(|name| exclude_types.contains(name));
            if unmirrored && is_carried_skipped_field(field) {
                field.carried_core_eligible = Some(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_decode_a_carried_usize_with_a_checked_conversion() {
        let decoded = decode("value", &TypeRef::Primitive(PrimitiveType::Usize), None).expect("usize is widened");
        assert!(decoded.starts_with("usize::try_from(value)"), "{decoded}");
    }
}
