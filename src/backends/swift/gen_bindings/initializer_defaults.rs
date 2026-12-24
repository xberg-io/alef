//! `[crates.swift] initializer_defaults`: every argument of a generated initializer whose Rust
//! default has a Swift spelling defaults to it, so adding a field does not break callers.
//!
//! A default that only Rust can compute (a `default = "path"` function, a variant that carries
//! data) has no spelling; that argument stays required.

use super::dto::{swift_field_type, swift_type_based_default, swift_typed_default_literal};
use super::enums::swift_variant_case;
use super::zero_arg_default::swift_constructor_default_literal;
use crate::backends::swift::type_map::SwiftMapper;
use crate::codegen::shared::binding_fields;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, TypeDef, TypeRef};
use std::collections::HashSet;

/// What a default expression may refer to.
#[derive(Clone, Copy)]
pub(super) struct DefaultNames<'a> {
    pub unit_enum_names: &'a HashSet<String>,
    pub zero_arg_constructible_names: &'a HashSet<String>,
}

/// The default of the initializer argument for `field`, or `None` when it must stay required.
pub(super) fn argument_default(
    owner: &TypeDef,
    field: &FieldDef,
    mapper: &SwiftMapper,
    names: DefaultNames<'_>,
) -> Option<String> {
    if let Some(literal) = swift_constructor_default_literal(owner, field) {
        return Some(literal);
    }
    let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
    let value_type = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    let default = field
        .typed_default
        .clone()
        .or_else(|| field.has_bare_serde_default().then_some(DefaultValue::Empty));
    let spelled = match (&default, value_type) {
        (Some(DefaultValue::EnumVariant(variant)), TypeRef::Named(name)) if names.unit_enum_names.contains(name) => {
            Some(format!(".{}", swift_variant_case(variant)))
        }
        (Some(value @ DefaultValue::ListLiteral(_)), _) => swift_typed_default_literal(value),
        (Some(DefaultValue::Empty), TypeRef::Named(name))
            if !optional && names.zero_arg_constructible_names.contains(name) =>
        {
            Some(format!("{}()", swift_field_type(mapper, value_type)))
        }
        (Some(DefaultValue::Empty), _) if !optional => swift_type_based_default(value_type),
        _ => None,
    };
    // `nil` is the Rust default only when nothing says the field starts out set. ~keep
    let starts_unset = matches!(default, None | Some(DefaultValue::None | DefaultValue::Empty));
    spelled.or_else(|| (optional && starts_unset).then(|| "nil".to_string()))
}

/// The DTOs whose initializer accepts no arguments under `initializer_defaults`.
///
/// A nested DTO default is spelled `TypeName()`, so membership depends on other members: the set
/// grows until it is stable.
pub(super) fn zero_arg_constructible_names(
    api: &ApiSurface,
    mapper: &SwiftMapper,
    known_dto_names: &HashSet<String>,
    unit_enum_names: &HashSet<String>,
) -> HashSet<String> {
    let mut constructible = HashSet::new();
    loop {
        let names = DefaultNames {
            unit_enum_names,
            zero_arg_constructible_names: &constructible,
        };
        let added: Vec<String> = api
            .types
            .iter()
            .filter(|ty| !ty.is_trait && !ty.is_opaque && ty.has_serde && !ty.fields.is_empty())
            .filter(|ty| known_dto_names.contains(&ty.name) && !constructible.contains(&ty.name))
            .filter(|ty| binding_fields(&ty.fields).all(|field| argument_default(ty, field, mapper, names).is_some()))
            .map(|ty| ty.name.clone())
            .collect();
        if added.is_empty() {
            return constructible;
        }
        constructible.extend(added);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, ty: TypeRef, typed_default: Option<DefaultValue>) -> FieldDef {
        FieldDef {
            name: name.into(),
            ty,
            typed_default,
            ..Default::default()
        }
    }

    #[test]
    fn defaults_cover_type_zeros_unit_variants_and_nested_settings() {
        let inner = TypeDef {
            name: "Inner".into(),
            has_serde: true,
            fields: vec![field("label", TypeRef::String, Some(DefaultValue::Empty))],
            ..Default::default()
        };
        let outer = TypeDef {
            name: "Outer".into(),
            has_serde: true,
            fields: vec![
                field(
                    "mode",
                    TypeRef::Named("Mode".into()),
                    Some(DefaultValue::EnumVariant("Fast".into())),
                ),
                field("inner", TypeRef::Named("Inner".into()), Some(DefaultValue::Empty)),
            ],
            ..Default::default()
        };
        // `Outer` comes first, so it only qualifies on the second pass.
        let api = ApiSurface {
            types: vec![outer.clone(), inner],
            ..Default::default()
        };
        let known = HashSet::from(["Outer".to_string(), "Inner".to_string()]);
        let enums = HashSet::from(["Mode".to_string()]);
        let constructible = zero_arg_constructible_names(&api, &SwiftMapper, &known, &enums);
        assert_eq!(constructible, known);
        let names = DefaultNames {
            unit_enum_names: &enums,
            zero_arg_constructible_names: &constructible,
        };
        let defaults: Vec<_> = outer
            .fields
            .iter()
            .map(|field| argument_default(&outer, field, &SwiftMapper, names))
            .collect();
        assert_eq!(defaults, [Some(".fast".to_string()), Some("Inner()".to_string())]);
    }

    #[test]
    fn an_optional_field_with_an_unspellable_default_is_not_nil() {
        let owner = TypeDef::default();
        let names = HashSet::new();
        let defaults = DefaultNames {
            unit_enum_names: &names,
            zero_arg_constructible_names: &names,
        };
        let of = |value| {
            let mut field = field("scheme", TypeRef::String, value);
            field.optional = true;
            argument_default(&owner, &field, &SwiftMapper, defaults)
        };
        assert_eq!(of(Some(DefaultValue::FunctionCall("default_scheme".into()))), None);
        assert_eq!(of(Some(DefaultValue::Unresolved("build()".into()))), None);
        assert_eq!(of(Some(DefaultValue::None)), Some("nil".to_string()));
        assert_eq!(of(None), Some("nil".to_string()));
    }

    #[test]
    fn a_default_computed_by_a_function_stays_required() {
        let owner = TypeDef::default();
        let field = field(
            "scheme",
            TypeRef::String,
            Some(DefaultValue::FunctionCall("default_scheme".into())),
        );
        let names = HashSet::new();
        let defaults = DefaultNames {
            unit_enum_names: &names,
            zero_arg_constructible_names: &names,
        };
        assert_eq!(argument_default(&owner, &field, &SwiftMapper, defaults), None);
    }
}
