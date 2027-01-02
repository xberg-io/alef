use super::{ResolvedNewtype, denotes_type_zero, resolve_typeref};
use crate::core::ir::{
    ApiSurface, DefaultValue, FieldDef, NewtypeContainer, NewtypeConversion, NewtypeWrapperMetadata, ParamDef, TypeRef,
};
use ahash::{AHashMap, AHashSet};

/// Drops the resolved newtypes, first recording the fields of those whose own default is not known
/// to be zero: `Default` returning `Timeout(30)` would otherwise read as `0` once the field is a
/// plain integer. A `#[serde(default = "path")]` field read as zero goes back to naming the uncalled
/// function. ~keep
pub(super) fn remove_newtypes(surface: &mut ApiSurface, resolved_paths: &AHashSet<String>) {
    let nonzero: AHashSet<String> = surface
        .types
        .iter()
        .filter(|typ| resolved_paths.contains(&typ.rust_path))
        .filter(|typ| !(typ.has_default && typ.fields[0].typed_default.as_ref().is_some_and(denotes_type_zero)))
        .map(|typ| typ.name.clone())
        .collect();
    surface.types.retain(|typ| !resolved_paths.contains(&typ.rust_path));

    for typ in &mut surface.types {
        for field in &mut typ.fields {
            let TypeRef::Named(name) = &field.ty else {
                continue;
            };
            if field.optional || !nonzero.contains(name) {
                continue;
            }
            typ.serde_deserialization
                .nonzero_newtype_fields
                .insert(field.name.clone());
            let Some(path) = field
                .default
                .as_deref()
                .and_then(|default| default.strip_prefix("serde(default = \""))
                .and_then(|default| default.strip_suffix("\")"))
            else {
                continue;
            };
            if typ.serde_deserialization.path_default_values.get(&field.name) == Some(&DefaultValue::Empty) {
                typ.serde_deserialization.path_default_values.remove(&field.name);
            }
            if field.typed_default == Some(DefaultValue::Empty) {
                field.typed_default = Some(DefaultValue::FunctionCall(path.to_string()));
            }
        }
    }
}

pub(super) fn resolve_field(newtype_map: &AHashMap<String, (TypeRef, ResolvedNewtype)>, field: &mut FieldDef) {
    let declared = field.ty.clone();
    let mut resolved = resolve_typeref(newtype_map, &mut field.ty, true);
    resolved.prepend_outer_optional(field.optional);
    field.newtype_wrapper = resolved.encode();
    // A newtype nested in a container can resolve without a recorded conversion, leaving a field
    // type that no longer names the core one, so its value cannot be carried. ~keep
    if field.newtype_wrapper.is_none() && field.ty != declared {
        field.core_field_wrapper_modeled = false;
    }
}

pub(super) fn resolve_function_typeref(
    newtype_map: &AHashMap<String, (TypeRef, ResolvedNewtype)>,
    ty: &mut TypeRef,
) -> ResolvedNewtype {
    match ty {
        TypeRef::Optional(inner) => resolve_function_typeref(newtype_map, inner)
            .promote_legacy()
            .prepend(NewtypeContainer::Optional),
        TypeRef::Vec(inner) => resolve_function_typeref(newtype_map, inner)
            .promote_legacy()
            .prepend(NewtypeContainer::Vec),
        TypeRef::Map(key, value) => {
            let key = resolve_function_typeref(newtype_map, key)
                .promote_legacy()
                .prepend(NewtypeContainer::MapKey);
            let value = resolve_function_typeref(newtype_map, value)
                .promote_legacy()
                .prepend(NewtypeContainer::MapValue);
            key.merge(value)
        }
        _ => resolve_typeref(newtype_map, ty, false),
    }
}

impl ResolvedNewtype {
    pub(super) fn promote_legacy(mut self) -> Self {
        if let Some(rust_path) = self.legacy.take() {
            self.explicit.push(NewtypeWrapperMetadata {
                rust_path,
                conversion: NewtypeConversion::TupleField,
                containers: vec![],
            });
        }
        self
    }
}

pub(super) fn resolve_parameter(
    newtype_map: &AHashMap<String, (TypeRef, ResolvedNewtype)>,
    param: &mut ParamDef,
) -> Option<String> {
    let mut resolved = resolve_function_typeref(newtype_map, &mut param.ty);
    if param.optional {
        resolved = resolved.promote_legacy();
    }
    resolved.prepend_outer_optional(param.optional);
    resolved.encode()
}
