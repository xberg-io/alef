//! Which error variant fields cross the JNI bridge into the Kotlin Android error classes.
//!
//! The JNI shim writes the fields and the Kotlin classes declare them, so both ask here: a field
//! that does not cross is declared nullable. ~keep

use crate::core::ir::{ApiSurface, CoreWrapper, ErrorVariant, FieldDef, TypeRef};
use ahash::AHashSet;

/// How the native side writes one variant field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CarriedField {
    /// Through the value's own `Serialize`.
    Serde,
    /// As whole milliseconds.
    Duration,
    /// As the text of the error's source, whose concrete type the binding cannot name.
    Source,
}

/// The types of `api` that serialize.
pub(crate) fn serde_type_names(api: &ApiSurface) -> AHashSet<&str> {
    let types = api.types.iter().filter(|typ| typ.has_serde && !typ.is_opaque);
    let enums = api.enums.iter().filter(|enum_def| enum_def.has_serde);
    types
        .map(|typ| typ.name.as_str())
        .chain(enums.map(|enum_def| enum_def.name.as_str()))
        .collect()
}

/// How `field` of `variant` crosses, or `None` when it cannot. A sensitive field never does.
pub(crate) fn carried_error_field(
    variant: &ErrorVariant,
    field: &FieldDef,
    serde_types: &AHashSet<&str>,
) -> Option<CarriedField> {
    let withheld = field.binding_excluded || field.sensitive || field.cfg.is_some();
    // A list of `Arc`s is read element by element; other inner wrappers cannot be read. ~keep
    let readable_elements = matches!(field.vec_inner_core_wrapper, CoreWrapper::None | CoreWrapper::Arc);
    if withheld || field.newtype_wrapper.is_some() || !readable_elements {
        return None;
    }
    let ty = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    if field.sanitized {
        let only_field_is_source = (variant.has_source || variant.is_transparent) && variant.fields.len() == 1;
        let is_source = field.name == "source" || only_field_is_source;
        return (is_source && matches!(ty, TypeRef::String)).then_some(CarriedField::Source);
    }
    if matches!(ty, TypeRef::Duration) {
        return (field.core_wrapper == CoreWrapper::None).then_some(CarriedField::Duration);
    }
    let wrapper_serializes = matches!(
        field.core_wrapper,
        CoreWrapper::None | CoreWrapper::Cow | CoreWrapper::Arc | CoreWrapper::Box | CoreWrapper::StaticStr
    );
    (wrapper_serializes && serializes(ty, serde_types)).then_some(CarriedField::Serde)
}

fn serializes(ty: &TypeRef, serde_types: &AHashSet<&str>) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json => true,
        TypeRef::Named(name) => serde_types.contains(name.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => serializes(inner, serde_types),
        TypeRef::Map(key, value) => serializes(key, serde_types) && serializes(value, serde_types),
        TypeRef::Bytes | TypeRef::Duration | TypeRef::Unit => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, ty: TypeRef) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            ..Default::default()
        }
    }

    fn carried(field: FieldDef, has_source: bool) -> Option<CarriedField> {
        let variant = ErrorVariant {
            has_source,
            fields: vec![field.clone()],
            ..Default::default()
        };
        carried_error_field(&variant, &field, &["Known"].into_iter().collect())
    }

    #[test]
    fn only_values_the_shim_can_write_are_carried() {
        let named = |name: &str| field("a", TypeRef::Named(name.to_string()));
        assert_eq!(carried(named("Known"), false), Some(CarriedField::Serde));
        assert_eq!(carried(named("Unknown"), false), None);
        assert_eq!(
            carried(field("a", TypeRef::Duration), false),
            Some(CarriedField::Duration)
        );
        assert_eq!(carried(field("a", TypeRef::Bytes), false), None);
        let secret = FieldDef {
            sensitive: true,
            ..field("token", TypeRef::String)
        };
        assert_eq!(carried(secret, false), None);
        let sanitized = FieldDef {
            sanitized: true,
            ..field("source", TypeRef::String)
        };
        assert_eq!(carried(sanitized.clone(), true), Some(CarriedField::Source));
        // thiserror takes a field named `source` as the source without an attribute. ~keep
        assert_eq!(carried(sanitized.clone(), false), Some(CarriedField::Source));
        let unnamed = FieldDef {
            name: "cause".to_string(),
            ..sanitized
        };
        assert_eq!(carried(unnamed.clone(), false), None);
        assert_eq!(carried(unnamed, true), Some(CarriedField::Source));
    }

    #[test]
    fn borrowed_and_boxed_text_is_carried() {
        for core_wrapper in [CoreWrapper::StaticStr, CoreWrapper::Box] {
            let text = FieldDef {
                core_wrapper,
                ..field("a", TypeRef::String)
            };
            assert_eq!(carried(text, false), Some(CarriedField::Serde));
        }
    }
}
