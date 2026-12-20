//! Which tagged-union variants the Kotlin binding emits as nested sealed subclasses, in the form
//! the field resolver needs to render a doc snippet that steps into one.
//!
//! ~keep The subclass is `<Union>.<Variant>`, the same spelling the assertion emitter's
//! `is {union_type}.{variant}` pattern uses. Only single-field variants with a `Named` payload
//! are listed, matching `FieldResolver::union_variant_payload`, which supplies the payload
//! property name at render time.

use crate::core::ir::{EnumDef, TypeRef};
use crate::e2e::field_access::VariantAccessorMap;

fn has_named_payload(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_named_payload(inner),
        _ => false,
    }
}

pub(super) fn build_variant_accessor_map(enums: &[EnumDef]) -> VariantAccessorMap {
    let mut map = VariantAccessorMap::default();
    for enum_def in enums {
        for variant in enum_def.variants.iter().filter(|variant| !variant.binding_excluded) {
            let [field] = variant.fields.as_slice() else {
                continue;
            };
            if !has_named_payload(&field.ty) {
                continue;
            }
            map.narrowing.insert(
                (enum_def.name.clone(), variant.name.clone()),
                format!("{}.{}", enum_def.name, variant.name),
            );
        }
    }
    map
}
