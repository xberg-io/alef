//! `[crates.dart] constructor_defaults`: every constructor argument of a type with a Rust `Default`
//! defaults to the Rust default.
//!
//! A value with a Dart constant that every platform accepts is a `const` default. The others
//! (`BigInt`, `Uint8List`, typed lists, and FRB's `PlatformInt64`, which is a `BigInt` on web) make
//! the argument nullable with a fallback, so the constructor cannot be `const`. With
//! flutter_rust_bridge, a value only Rust can compute comes from a synchronous call into the crate;
//! the `dart:ffi` style has no such call and keeps that argument required. A nested struct default
//! is `Name()`, which is only valid when every argument of `Name` itself has a default.
//!
//! Without the option, and for a type without `Default` either way, the arguments of fields with a
//! serde default still default to it, as far as Dart can write the value itself.

use std::collections::HashSet;

use crate::backends::dart::type_map::dart_primitive_is_bigint;
use crate::codegen::naming::{dart_value_identifier, pascal_to_camel, public_field_name};
use crate::codegen::serde_default::{OmittedDefault, omitted_default};
use crate::codegen::shared::binding_fields;
use crate::core::config::Language;
use crate::core::ir::{ApiSurface, DefaultValue, FieldDef, PrimitiveType, TypeDef, TypeRef};
use heck::{ToLowerCamelCase, ToSnakeCase};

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
    /// Whether this surface types `primitive` as `BigInt`. The `dart:ffi` style types `usize` as
    /// `int`.
    pub(super) fn is_bigint(self, primitive: &PrimitiveType) -> bool {
        dart_primitive_is_bigint(primitive) && !(self == Self::Ffi && *primitive == PrimitiveType::Usize)
    }

    pub(super) fn is_plain_list(self, element: &TypeRef) -> bool {
        match element {
            TypeRef::Primitive(primitive) => self == Self::Ffi || *primitive == PrimitiveType::Bool,
            TypeRef::Duration => self == Self::Ffi,
            _ => true,
        }
    }
}

/// The largest integer magnitude a JavaScript number, and so a web Dart literal, holds exactly.
pub(super) const MAX_WEB_INTEGER: u64 = 1 << 53;

/// Where the value of a defaulted constructor argument comes from.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum FieldDefault {
    /// A Dart constant, written as the parameter default.
    Const(String),
    /// A Dart expression evaluated when the argument is omitted.
    Dart(String),
    /// The field of the value the Rust `Default` builds (flutter_rust_bridge only).
    Rust,
}

impl FieldDefault {
    fn new(constant: bool, expression: String) -> Self {
        if constant {
            Self::Const(expression)
        } else {
            Self::Dart(expression)
        }
    }
}

pub(super) struct FieldDefaults<'a> {
    api: &'a ApiSurface,
    surface: Surface,
    /// `[crates.dart] constructor_defaults`: cover the types with a Rust `Default`.
    rust_defaults: bool,
    /// Types whose constructor accepts no arguments.
    constructible: HashSet<&'a str>,
    /// The constructible types whose constructor stays `const`.
    const_constructible: HashSet<&'a str>,
}

impl<'a> FieldDefaults<'a> {
    pub(super) fn new(
        api: &'a ApiSurface,
        surface: Surface,
        exclude_types: &HashSet<&str>,
        rust_defaults: bool,
    ) -> Self {
        let mut defaults = Self {
            api,
            surface,
            rust_defaults,
            constructible: HashSet::new(),
            const_constructible: HashSet::new(),
        };
        // A nested default depends on other members, so the sets grow until they are stable.
        loop {
            let mut changed = false;
            for ty in &api.types {
                if !defaults.may_be_constructible(ty, exclude_types) {
                    continue;
                }
                let values: Option<Vec<_>> = binding_fields(&ty.fields)
                    .map(|field| defaults.default_for(ty, field))
                    .collect();
                let Some(values) = values else {
                    continue;
                };
                changed |= defaults.constructible.insert(&ty.name);
                if values.iter().all(|value| matches!(value, FieldDefault::Const(_))) {
                    changed |= defaults.const_constructible.insert(&ty.name);
                }
            }
            if !changed {
                return defaults;
            }
        }
    }

    fn may_be_constructible(&self, ty: &TypeDef, exclude_types: &HashSet<&str>) -> bool {
        // The FFI style emits a field-less type as an opaque handle class, which needs a pointer.
        self.covers(ty)
            && !exclude_types.contains(ty.name.as_str())
            && (self.surface == Surface::Frb || binding_fields(&ty.fields).next().is_some())
    }

    /// Whether any argument of `ty` can have a default.
    fn covers(&self, ty: &TypeDef) -> bool {
        if ty.is_opaque || ty.is_trait || ty.binding_excluded {
            return false;
        }
        if ty.has_default {
            return self.rust_defaults;
        }
        binding_fields(&ty.fields).any(|field| omitted_default(ty, field).is_some())
    }

    /// The default of the argument of `field`, or `None` when it must stay required.
    pub(super) fn default_for(&self, owner: &TypeDef, field: &FieldDef) -> Option<FieldDefault> {
        if !self.covers(owner) || field.sanitized || field.cfg.is_some() || field.name.starts_with('_') {
            return None;
        }
        if owner.has_default {
            return self.value_default(field, field.typed_default.as_ref()?);
        }
        let value = match omitted_default(owner, field)? {
            OmittedDefault::Trait => &DefaultValue::Empty,
            OmittedDefault::Value(value) => value,
            OmittedDefault::Call(_) => return None,
        };
        match self.value_default(field, value)? {
            // There is no Rust `Default` of the owner to read the value from.
            FieldDefault::Rust => None,
            // A `dart:ffi` class with a fallback is written out without `@freezed`. ~keep
            FieldDefault::Dart(_) if self.surface == Surface::Ffi => None,
            default => Some(default),
        }
    }

    fn value_default(&self, field: &FieldDef, value: &DefaultValue) -> Option<FieldDefault> {
        let (ty, optional) = match &field.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, field.optional),
        };
        if optional && matches!(value, DefaultValue::None | DefaultValue::Empty) {
            return Some(FieldDefault::Const("null".into()));
        }
        match self.render(ty, value) {
            // A `dart:ffi` factory cannot tell an omitted nullable argument from `null`. ~keep
            Some(FieldDefault::Dart(_)) if optional && self.surface == Surface::Ffi => None,
            None if self.surface == Surface::Frb => Some(FieldDefault::Rust),
            default => default,
        }
    }

    fn render(&self, ty: &TypeRef, value: &DefaultValue) -> Option<FieldDefault> {
        match (value, ty) {
            (DefaultValue::BoolLiteral(value), TypeRef::Primitive(PrimitiveType::Bool)) => {
                Some(FieldDefault::Const(value.to_string()))
            }
            (DefaultValue::StringLiteral(_), TypeRef::String | TypeRef::Path | TypeRef::Char) => {
                super::constructor_defaults::string_literal(value).map(FieldDefault::Const)
            }
            (DefaultValue::IntLiteral(value), TypeRef::Primitive(primitive)) if *primitive != PrimitiveType::Bool => {
                if self.surface.is_bigint(primitive) {
                    Some(FieldDefault::Dart(big_int(*value)))
                } else {
                    self.integer(*value)
                }
            }
            // Extraction folds `Duration` defaults to milliseconds, which is what FRB carries. ~keep
            (DefaultValue::IntLiteral(value), TypeRef::Duration) => match self.surface {
                Surface::Frb => self.integer(*value),
                Surface::Ffi => Some(FieldDefault::Const(format!("const Duration(milliseconds: {value})"))),
            },
            (DefaultValue::FloatLiteral(value), TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64)) => {
                crate::codegen::shared::float_literal_digits(*value).map(FieldDefault::Const)
            }
            (DefaultValue::EnumVariant(variant), TypeRef::Named(name)) => {
                self.unit_variant(name, Some(variant)).map(FieldDefault::Const)
            }
            (DefaultValue::ListLiteral(items), TypeRef::Vec(element)) => self.list(element, items),
            (DefaultValue::ListLiteral(items), TypeRef::Bytes) => typed_list("Uint8List", items),
            (DefaultValue::Empty, ty) => self.zero(ty),
            _ => None,
        }
    }

    fn integer(&self, value: i64) -> Option<FieldDefault> {
        match self.surface {
            Surface::Ffi => Some(FieldDefault::Const(value.to_string())),
            Surface::Frb if value.unsigned_abs() <= MAX_WEB_INTEGER => {
                Some(FieldDefault::Dart(format!("PlatformInt64Util.from({value})")))
            }
            Surface::Frb => None,
        }
    }

    fn list(&self, element: &TypeRef, items: &[DefaultValue]) -> Option<FieldDefault> {
        if !self.surface.is_plain_list(element) {
            return typed_list(typed_list_name(element)?, items);
        }
        let mut constant = true;
        let mut values = Vec::with_capacity(items.len());
        for item in items {
            match self.render(element, item)? {
                FieldDefault::Const(value) => values.push(value),
                FieldDefault::Dart(value) => {
                    constant = false;
                    values.push(value);
                }
                FieldDefault::Rust => return None,
            }
        }
        let prefix = if constant { "const " } else { "" };
        Some(FieldDefault::new(constant, format!("{prefix}[{}]", values.join(", "))))
    }

    fn zero(&self, ty: &TypeRef) -> Option<FieldDefault> {
        let literal = match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => "false",
            TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => "0.0",
            TypeRef::Primitive(primitive) if self.surface.is_bigint(primitive) => {
                return Some(FieldDefault::Dart("BigInt.zero".into()));
            }
            TypeRef::Primitive(_) => return self.integer(0),
            TypeRef::String | TypeRef::Path => "\"\"",
            TypeRef::Bytes => return Some(FieldDefault::Dart("Uint8List(0)".into())),
            TypeRef::Vec(element) if self.surface.is_plain_list(element) => "const []",
            TypeRef::Vec(element) => {
                return Some(FieldDefault::Dart(format!("{}(0)", typed_list_name(element)?)));
            }
            TypeRef::Map(_, _) => "const {}",
            TypeRef::Duration if self.surface == Surface::Ffi => "Duration.zero",
            TypeRef::Duration => return self.integer(0),
            TypeRef::Named(name) if self.const_constructible.contains(name.as_str()) => {
                return Some(FieldDefault::Const(format!("const {name}()")));
            }
            TypeRef::Named(name) if self.constructible.contains(name.as_str()) => {
                return Some(FieldDefault::Dart(format!("{name}()")));
            }
            TypeRef::Named(name) => return self.unit_variant(name, None).map(FieldDefault::Const),
            _ => return None,
        };
        Some(FieldDefault::Const(literal.into()))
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
    /// to rewrite the constructors flutter_rust_bridge generated, and the functions those
    /// constructors call for the values only Rust can compute.
    pub(super) fn frb_items(&self, exclude_types: &HashSet<&str>, source_crate_name: &str) -> String {
        let mut items = String::new();
        for ty in self
            .api
            .types
            .iter()
            .filter(|ty| self.covers(ty) && !exclude_types.contains(ty.name.as_str()))
        {
            let mut calls_rust = false;
            for field in binding_fields(&ty.fields) {
                let Some(default) = self.default_for(ty, field) else {
                    continue;
                };
                let name = public_field_name(Language::Dart, &field.name, None);
                let (kind, value) = match default {
                    FieldDefault::Const(value) => ("default", value),
                    FieldDefault::Dart(value) => ("fallback", value),
                    FieldDefault::Rust => {
                        calls_rust = true;
                        ("fallback", format!("alefDefault{}().{name}", ty.name))
                    }
                };
                push_marker(&mut items, kind, &ty.name, &name, &value);
            }
            // A carried field is nullable, and `null` means "built in Dart".
            let carried = ty
                .has_default
                .then(|| crate::codegen::skipped_fields::carried_skipped_fields(ty));
            for field in carried.into_iter().flatten() {
                let storage = crate::codegen::skipped_fields::carried_field_name(&field.name);
                let name = storage.trim_start_matches('_').to_lower_camel_case();
                push_marker(&mut items, "default", &ty.name, &name, "null");
            }
            if calls_rust {
                push_default_function(&mut items, ty, source_crate_name);
            }
        }
        items
    }
}

/// `BigInt` has no constant form; a value past the web's exact integers is parsed from text.
pub(super) fn big_int(value: i64) -> String {
    if value.unsigned_abs() <= MAX_WEB_INTEGER {
        format!("BigInt.from({value})")
    } else {
        format!("BigInt.parse(\"{value}\")")
    }
}

fn typed_list(name: &str, items: &[DefaultValue]) -> Option<FieldDefault> {
    let values = items.iter().map(typed_list_item).collect::<Option<Vec<_>>>()?;
    Some(FieldDefault::Dart(format!("{name}.fromList([{}])", values.join(", "))))
}

/// An element of a typed list literal, when Dart can write it on every platform.
pub(super) fn typed_list_item(item: &DefaultValue) -> Option<String> {
    match item {
        DefaultValue::IntLiteral(value) if value.unsigned_abs() <= MAX_WEB_INTEGER => Some(value.to_string()),
        DefaultValue::FloatLiteral(value) => crate::codegen::shared::float_literal_digits(*value),
        _ => None,
    }
}

/// The typed list flutter_rust_bridge declares for a vector of `element`.
pub(super) fn typed_list_name(element: &TypeRef) -> Option<&'static str> {
    match element {
        TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => Some("Float64List"),
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => Some("Uint64List"),
        TypeRef::Primitive(PrimitiveType::Bool) => None,
        TypeRef::Primitive(_) | TypeRef::Duration => Some("Int64List"),
        _ => None,
    }
}

fn push_default_function(items: &mut String, ty: &TypeDef, source_crate_name: &str) {
    let name = &ty.name;
    let core_ty = if ty.rust_path.is_empty() {
        format!("{source_crate_name}::{name}")
    } else {
        ty.rust_path.replace('-', "_")
    };
    let cfg = ty
        .cfg
        .as_ref()
        .map(|cfg| format!("#[cfg({cfg})]\n"))
        .unwrap_or_default();
    let function = name.to_snake_case();
    items.push_str(&format!(
        "\n{cfg}#[frb(sync, name = \"alefDefault{name}\")]\npub fn alef_default_{function}() -> {name} {{\n    \
         {name}::from(<{core_ty} as ::core::default::Default>::default())\n}}\n"
    ));
}

fn push_marker(markers: &mut String, kind: &str, owner: &str, field: &str, value: &str) {
    let metadata = serde_json::json!([owner, field, value]);
    markers.push_str(&format!("// ~keep alef-field-{kind}: {metadata}\n"));
}
