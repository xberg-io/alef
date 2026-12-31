//! Which enum returns are written by their serde form and which need a generated name.

use crate::core::ir::{ApiSurface, TypeRef, ValueTrait};

/// Whether serde writes every value of `enum_def` as its variant's wire name, variants left out of
/// the binding included. `serde(into)` and a skipped variant are not recorded in the IR.
pub(super) fn serializes_as_variant_string(enum_def: &crate::core::ir::EnumDef) -> bool {
    enum_def.has_serde
        && !enum_def.serde_untagged
        && enum_def.serde_tag.is_none()
        && enum_def
            .variants
            .iter()
            .chain(&enum_def.excluded_variants)
            .all(|variant| variant.fields.is_empty() && !variant.originally_had_data_fields && !variant.serde_untagged)
}

/// Whether the source records `serde::Serialize` for `enum_def`.
pub(super) fn derives_serialize(api: &ApiSurface, enum_def: &crate::core::ir::EnumDef) -> bool {
    let traits = &api.docs_only.value_traits;
    traits
        .get(&enum_def.original_rust_path)
        .or_else(|| traits.get(&enum_def.rust_path))
        .is_some_and(|traits| traits.contains(&ValueTrait::Serialize))
}

/// Whether `enum_def` has serde, or derives `Serialize` alone.
pub(super) fn serializes(api: &ApiSurface, enum_def: &crate::core::ir::EnumDef) -> bool {
    enum_def.has_serde || derives_serialize(api, enum_def)
}

/// Whether a function or method returns the enum `name`, by itself or, with `wrapped`, in an
/// `Option` or a `Vec`.
pub(super) fn returns_enum(api: &ApiSurface, name: &str, wrapped: bool) -> bool {
    let methods = api
        .types
        .iter()
        .flat_map(|typ| &typ.methods)
        .map(|method| &method.return_type);
    api.functions
        .iter()
        .map(|function| &function.return_type)
        .chain(methods)
        .any(|ty| match ty {
            TypeRef::Optional(inner) | TypeRef::Vec(inner) if wrapped => {
                matches!(inner.as_ref(), TypeRef::Named(named) if named == name)
            }
            other => matches!(other, TypeRef::Named(named) if named == name),
        })
}
