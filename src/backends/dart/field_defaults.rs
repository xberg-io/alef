//! `[crates.dart] constructor_defaults`: every constructor argument of a type with a Rust `Default`
//! whose value is a Dart constant defaults to it.
//!
//! A Dart default must be `const`. `BigInt`, `Uint8List` and the typed lists flutter_rust_bridge
//! uses for numeric vectors have no constant form, and neither does a value only Rust can compute;
//! those arguments stay required. A nested struct default is `const Name()`, which is only valid
//! when every argument of `Name` itself has a default.

use std::collections::HashSet;

use crate::backends::dart::type_map::dart_primitive_is_bigint;
use crate::codegen::naming::{dart_value_identifier, pascal_to_camel, public_field_name};
use crate::codegen::shared::binding_fields;
use crate::core::config::Language;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, PrimitiveType, TypeDef, TypeRef};
use heck::ToLowerCamelCase;

/// Which Dart classes the defaults are written into; they differ in numeric and duration types.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Surface {
    /// Classes flutter_rust_bridge generates from the Rust mirror.
    Frb,
    /// `@freezed` classes of the `dart:ffi` style.
    Ffi,
}

impl Surface {
    /// Whether a vector of `element` is a Dart `List`, not a typed list without a constant form.
    /// FRB carries integers, floats and durations (as milliseconds) in typed lists.
    pub(super) fn is_plain_list(self, element: &TypeRef) -> bool {
        match element {
            TypeRef::Primitive(primitive) => self == Self::Ffi || *primitive == PrimitiveType::Bool,
            TypeRef::Duration => self == Self::Ffi,
            _ => true,
        }
    }
}

pub(super) struct FieldDefaults<'a> {
    api: &'a ApiSurface,
    surface: Surface,
    /// Types whose constructor accepts no arguments.
    constructible: HashSet<&'a str>,
}

impl<'a> FieldDefaults<'a> {
    pub(super) fn new(api: &'a ApiSurface, surface: Surface, exclude_types: &HashSet<&str>) -> Self {
        let mut defaults = Self {
            api,
            surface,
            constructible: HashSet::new(),
        };
        // A nested default depends on other members, so the set grows until it is stable.
        loop {
            let added: Vec<&str> = api
                .types
                .iter()
                .filter(|ty| has_constructor_defaults(ty) && !exclude_types.contains(ty.name.as_str()))
                // The FFI style emits a field-less type as an opaque handle class, which needs a pointer.
                .filter(|ty| surface == Surface::Frb || binding_fields(&ty.fields).next().is_some())
                .filter(|ty| !defaults.constructible.contains(ty.name.as_str()))
                .filter(|ty| binding_fields(&ty.fields).all(|field| defaults.literal(ty, field).is_some()))
                .map(|ty| ty.name.as_str())
                .collect();
            if added.is_empty() {
                return defaults;
            }
            defaults.constructible.extend(added);
        }
    }

    /// The Dart constant for the argument of `field`, or `None` when it must stay required.
    pub(super) fn literal(&self, owner: &TypeDef, field: &FieldDef) -> Option<String> {
        if !has_constructor_defaults(owner) || field.sanitized || field.cfg.is_some() || field.name.starts_with('_') {
            return None;
        }
        let value = field.typed_default.as_ref()?;
        let (ty, optional) = match &field.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, field.optional),
        };
        if optional && matches!(value, DefaultValue::None | DefaultValue::Empty) {
            return Some("null".into());
        }
        self.render(ty, value)
    }

    fn render(&self, ty: &TypeRef, value: &DefaultValue) -> Option<String> {
        match (value, ty) {
            (DefaultValue::BoolLiteral(value), TypeRef::Primitive(PrimitiveType::Bool)) => Some(value.to_string()),
            (DefaultValue::StringLiteral(_), TypeRef::String | TypeRef::Path | TypeRef::Char) => {
                super::constructor_defaults::string_literal(value)
            }
            (DefaultValue::IntLiteral(value), TypeRef::Primitive(primitive))
                if *primitive != PrimitiveType::Bool && !dart_primitive_is_bigint(primitive) =>
            {
                Some(value.to_string())
            }
            // Extraction folds `Duration` defaults to milliseconds, which is what FRB carries. ~keep
            (DefaultValue::IntLiteral(value), TypeRef::Duration) => Some(match self.surface {
                Surface::Frb => value.to_string(),
                Surface::Ffi => format!("const Duration(milliseconds: {value})"),
            }),
            (DefaultValue::FloatLiteral(value), TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64)) => {
                crate::codegen::shared::float_literal_digits(*value)
            }
            (DefaultValue::EnumVariant(variant), TypeRef::Named(name)) => self.unit_variant(name, Some(variant)),
            (DefaultValue::ListLiteral(items), TypeRef::Vec(element)) if self.surface.is_plain_list(element) => {
                let values = items
                    .iter()
                    .map(|item| self.render(element, item))
                    .collect::<Option<Vec<_>>>()?;
                Some(format!("const [{}]", values.join(", ")))
            }
            (DefaultValue::Empty, ty) => self.zero(ty),
            _ => None,
        }
    }

    fn zero(&self, ty: &TypeRef) -> Option<String> {
        let literal = match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => "false",
            TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => "0.0",
            TypeRef::Primitive(primitive) if !dart_primitive_is_bigint(primitive) => "0",
            TypeRef::String | TypeRef::Path => "\"\"",
            TypeRef::Vec(element) if self.surface.is_plain_list(element) => "const []",
            TypeRef::Map(_, _) => "const {}",
            TypeRef::Duration if self.surface == Surface::Ffi => "Duration.zero",
            TypeRef::Duration => "0",
            TypeRef::Named(name) if self.constructible.contains(name.as_str()) => {
                return Some(format!("const {name}()"));
            }
            TypeRef::Named(name) => return self.unit_variant(name, None),
            _ => return None,
        };
        Some(literal.into())
    }

    /// `Name.variant` for an enum without payloads: the given variant, or else the default one.
    fn unit_variant(&self, name: &str, variant: Option<&str>) -> Option<String> {
        let en = self.api.enums.iter().find(|en| en.name == name)?;
        if en.variants.iter().any(|variant| !variant.fields.is_empty()) {
            return None;
        }
        let found = en.variants.iter().find(|candidate| match variant {
            Some(variant) => candidate.name == variant,
            None => candidate.is_default,
        })?;
        Some(format!(
            "{name}.{}",
            dart_value_identifier(&pascal_to_camel(&found.name))
        ))
    }

    /// The comment lines [`super::apply_constructor_defaults`] reads back from the mirror crate
    /// to rewrite the constructors flutter_rust_bridge generated.
    pub(super) fn frb_markers(&self, exclude_types: &HashSet<&str>) -> String {
        let mut markers = String::new();
        for ty in self
            .api
            .types
            .iter()
            .filter(|ty| has_constructor_defaults(ty) && !exclude_types.contains(ty.name.as_str()))
        {
            for field in binding_fields(&ty.fields) {
                if let Some(value) = self.literal(ty, field) {
                    let name = public_field_name(Language::Dart, &field.name, None);
                    push_marker(&mut markers, &ty.name, &name, &value);
                }
            }
            // A carried field is nullable, and `null` means "built in Dart".
            for field in crate::codegen::skipped_fields::carried_skipped_fields(ty) {
                let storage = crate::codegen::skipped_fields::carried_field_name(&field.name);
                let name = storage.trim_start_matches('_').to_lower_camel_case();
                push_marker(&mut markers, &ty.name, &name, "null");
            }
        }
        markers
    }
}

fn has_constructor_defaults(ty: &TypeDef) -> bool {
    ty.has_default && !ty.is_opaque && !ty.is_trait && !ty.binding_excluded
}

fn push_marker(markers: &mut String, owner: &str, field: &str, value: &str) {
    let metadata = serde_json::json!([owner, field, value]);
    markers.push_str(&format!("// ~keep alef-field-default: {metadata}\n"));
}
