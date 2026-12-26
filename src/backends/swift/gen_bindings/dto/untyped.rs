//! Fields serde writes that have no typed Swift form.
//!
//! Omitting one from a first-class struct loses it: a caller cannot read the value Rust returned.
//! The struct holds it as an untyped `JSONValue?` instead. A nil value writes no key, so an input
//! still lets the core fill its default, and a returned value round-trips through `intoRust()`.

use super::{FirstClassClassifier, InlineRecursion};
use crate::backends::swift::gen_rust_crate::feature_gate::cfg_satisfied;
use crate::codegen::shared::binding_fields;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};
use heck::ToSnakeCase;
use std::collections::HashSet;

/// The fields of the first-class struct `ty` that it holds untyped.
///
/// `serde(skip)` fields are not on the wire. `[crates.swift] exclude_fields` and fields gated off by
/// an unconfigured feature are not part of the binding at all. A flattened bag has no key of its own.
pub(crate) fn untyped_fields<'a>(
    ty: &'a TypeDef,
    classifier: &FirstClassClassifier,
    recursion: &InlineRecursion,
    exclude_fields: &HashSet<String>,
    configured_features: &HashSet<&str>,
) -> Vec<&'a FieldDef> {
    if !classifier.is_first_class_struct(ty) {
        return Vec::new();
    }
    binding_fields(&ty.fields)
        .filter(|field| !field.serde_skip && !field.serde_flatten)
        .filter(|field| !classifier.field_emitted(field, &ty.name, recursion))
        .filter(|field| cfg_satisfied(field.cfg.as_deref(), configured_features))
        .filter(|field| !exclude_fields.contains(&format!("{}.{}", ty.name, field.name.to_snake_case())))
        .collect()
}

/// The stored property standing in for an untyped field: same name and wire key, `JSONValue?`.
pub(super) fn stand_in(field: &FieldDef) -> FieldDef {
    FieldDef {
        name: field.name.clone(),
        ty: TypeRef::Json,
        optional: true,
        doc: field.doc.clone(),
        serde_rename: field.serde_rename.clone(),
        serde_skip_serializing_if: true,
        ..Default::default()
    }
}
