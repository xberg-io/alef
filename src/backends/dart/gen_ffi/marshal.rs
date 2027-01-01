//! Parameters the C ABI takes in another form than the Dart value: a list or map as JSON text, a
//! struct as a handle built from JSON, a fieldless enum as its discriminant and bytes as a pointer
//! and a length. A shape none of these carries faithfully fails generation.

use std::collections::{BTreeMap, HashSet};

use crate::codegen::naming::{
    PublicIdentifierKind, public_field_name, public_host_identifier, wire_field_name, wire_variant_value,
};
use crate::codegen::shared::binding_fields;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, FieldDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

use crate::backends::dart::template_env::render;

use super::type_map::{dart_param_name, param_shape};

mod returns;
pub(super) use returns::ReturnPlan;

/// How one parameter reaches the C function.
pub(super) enum ParamPlan {
    /// Scalars and strings, which `type_map` marshals.
    Plain,
    /// A `Vec` or `Map`: the expression building the JSON value of the non-null argument.
    Json(String),
    /// A struct: its type name and the expression building its JSON value.
    Handle {
        type_name: String,
        value: String,
    },
    /// A fieldless enum: the discriminant expression.
    Discriminant(String),
    Bytes,
}

/// Plans parameters and collects the Dart declarations the plans call.
pub(super) struct Marshaller<'a> {
    api: &'a ApiSurface,
    config: &'a ResolvedCrateConfig,
    prefix: &'a str,
    excluded_types: HashSet<&'a str>,
    enum_features: &'a HashSet<&'a str>,
    declarations: BTreeMap<String, String>,
}

/// The reason a shape cannot be marshalled.
type Shape<T> = Result<T, String>;

impl<'a> Marshaller<'a> {
    pub(super) fn new(
        api: &'a ApiSurface,
        config: &'a ResolvedCrateConfig,
        prefix: &'a str,
        enum_features: &'a HashSet<&'a str>,
    ) -> Self {
        let dart = config.dart.iter().flat_map(|dart| dart.exclude_types.iter());
        let ffi = config.ffi.iter().flat_map(|ffi| ffi.exclude_types.iter());
        Self {
            api,
            config,
            prefix,
            excluded_types: dart.chain(ffi).map(String::as_str).collect(),
            enum_features,
            declarations: BTreeMap::new(),
        }
    }

    /// The declarations every planned parameter needs.
    pub(super) fn declarations(self) -> String {
        self.declarations.into_values().collect()
    }

    pub(super) fn plan(&mut self, function: &str, param: &ParamDef) -> anyhow::Result<ParamPlan> {
        self.plan_shape(param).map_err(|reason| {
            anyhow::anyhow!(
                "dart:ffi backend: parameter `{}` of function `{function}` cannot be marshalled: {reason}; add \
                 `{function}` to `[crates.dart] exclude_functions`, or use the default `frb` style",
                param.name
            )
        })
    }

    fn plan_shape(&mut self, param: &ParamDef) -> Shape<ParamPlan> {
        let (ty, optional) = param_shape(param);
        let name = dart_param_name(&param.name);
        Ok(match ty {
            TypeRef::Vec(_) | TypeRef::Map(_, _) => ParamPlan::Json(self.encode(ty, &name, 0)?),
            TypeRef::Bytes => ParamPlan::Bytes,
            TypeRef::Named(type_name) => {
                if let Some(en) = self.api.enums.iter().find(|en| &en.name == type_name) {
                    ParamPlan::Discriminant(self.discriminant(en, &name, optional)?)
                } else {
                    let value = self.encode(ty, &name, 0)?;
                    self.declare_handle(type_name)?;
                    ParamPlan::Handle {
                        type_name: type_name.clone(),
                        value,
                    }
                }
            }
            _ => ParamPlan::Plain,
        })
    }

    /// The Dart expression building the JSON value of `value`, a non-null Dart value of type `ty`.
    fn encode(&mut self, ty: &TypeRef, value: &str, depth: usize) -> Shape<String> {
        Ok(match ty {
            TypeRef::Primitive(_) | TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Bytes => {
                value.to_string()
            }
            TypeRef::Json => format!("jsonDecode({value})"),
            TypeRef::Duration => {
                let helper = render("ffi_wire_duration.jinja", crate::alef_context! {});
                self.declarations.insert("_alefWireDuration".to_string(), helper);
                format!("_alefWireDuration({value})")
            }
            TypeRef::Optional(inner) => {
                let binding = format!("v{depth}");
                let encoded = self.encode(inner, &binding, depth + 1)?;
                if encoded == binding {
                    value.to_string()
                } else {
                    format!("switch ({value}) {{ null => null, final {binding} => {encoded} }}")
                }
            }
            TypeRef::Vec(inner) => {
                let binding = format!("x{depth}");
                let encoded = self.encode(inner, &binding, depth + 1)?;
                if encoded == binding {
                    value.to_string()
                } else {
                    format!("[for (final {binding} in {value}) {encoded}]")
                }
            }
            TypeRef::Map(key, item) => {
                let entry = format!("e{depth}");
                let entry_key = format!("{entry}.key");
                let entry_value = format!("{entry}.value");
                let encoded_key = match key.as_ref() {
                    TypeRef::String | TypeRef::Char | TypeRef::Path => entry_key.clone(),
                    TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => {
                        return Err("a float map key has no JSON form".to_string());
                    }
                    TypeRef::Primitive(_) => format!("{entry_key}.toString()"),
                    TypeRef::Named(name) if self.api.enums.iter().any(|en| &en.name == name) => {
                        self.encode(key, &entry_key, depth + 1)?
                    }
                    other => return Err(format!("a map key of type {other:?} has no JSON form")),
                };
                let encoded_item = self.encode(item, &entry_value, depth + 1)?;
                if encoded_key == entry_key && encoded_item == entry_value {
                    value.to_string()
                } else {
                    format!("{{for (final {entry} in {value}.entries) {encoded_key}: {encoded_item}}}")
                }
            }
            TypeRef::Named(name) => {
                self.declare_encoder(name)?;
                format!("_alefWire{name}({value})")
            }
            TypeRef::Unit => return Err("a unit value has no JSON form".to_string()),
        })
    }

    fn declare_encoder(&mut self, name: &str) -> Shape<()> {
        if self.excluded_types.contains(name) {
            return Err(format!("type `{name}` is excluded"));
        }
        let key = format!("_alefWire{name}");
        if self.declarations.contains_key(&key) {
            return Ok(());
        }
        // Reserved first, so a recursive type ends here.
        self.declarations.insert(key.clone(), String::new());
        let api = self.api;
        let encoder = if let Some(en) = api.enums.iter().find(|en| en.name == name) {
            self.enum_encoder(en)?
        } else if let Some(ty) = api.types.iter().find(|ty| ty.name == name) {
            self.struct_encoder(ty)?
        } else {
            return Err(format!("type `{name}` is not part of the API"));
        };
        self.declarations.insert(key, encoder);
        Ok(())
    }

    /// Whether serde writes `ty` as an object of the fields the Dart class declares.
    fn require_plain_struct(&self, ty: &TypeDef) -> Shape<()> {
        let plain = !ty.is_opaque
            && !ty.is_trait
            && !ty.binding_excluded
            && !ty.has_lifetime_params
            && !ty.fields.is_empty()
            && ty.has_serde
            && ty.serde_container_conversion == Default::default()
            && !ty.fields.iter().any(|field| field.name == "_0");
        if plain {
            Ok(())
        } else {
            Err(format!("`{}` is not a plain serde struct", ty.name))
        }
    }

    fn struct_encoder(&mut self, ty: &TypeDef) -> Shape<String> {
        let name = &ty.name;
        self.require_plain_struct(ty)?;
        let mut entries = Vec::new();
        for field in binding_fields(&ty.fields).filter(|field| !field.serde_skip) {
            let (wire, encoded) = self.field_entry(ty, field)?;
            entries.push(minijinja::context! { wire => wire, value => encoded });
        }
        Ok(render("ffi_wire_struct.jinja", crate::alef_context! { name, entries }))
    }

    fn field_entry(&mut self, ty: &TypeDef, field: &FieldDef) -> Shape<(String, String)> {
        if field.serde_flatten || field.serde_with.is_some() || field.sanitized {
            return Err(format!(
                "field `{}.{}` has a wire form the binding does not know",
                ty.name, field.name
            ));
        }
        let renamed = self.config.resolve_field_name(Language::Dart, &ty.name, &field.name);
        let member = public_field_name(Language::Dart, &field.name, renamed.as_deref());
        let value = format!("value.{member}");
        let encoded = match (&field.ty, field.optional) {
            (TypeRef::Optional(_), _) | (_, false) => self.encode(&field.ty, &value, 0)?,
            (inner, true) => self.encode(&TypeRef::Optional(Box::new(inner.clone())), &value, 0)?,
        };
        let wire = wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            ty.serde_rename_all.as_deref(),
        );
        Ok((dart_string(&wire), encoded))
    }

    /// The variants of a fieldless enum this binding declares, with their declaration indices.
    fn variants(&self, en: &'a EnumDef) -> Shape<Vec<(usize, &'a crate::core::ir::EnumVariant)>> {
        if !crate::backends::ffi::type_map::is_fieldless(en) {
            return Err(format!("enum `{}` carries data, which its Dart enum drops", en.name));
        }
        if self.excluded_types.contains(en.name.as_str()) {
            return Err(format!("type `{}` is excluded", en.name));
        }
        let host = crate::codegen::cfg::is_host_owned_rust_path(&self.api.crate_name, &en.rust_path);
        Ok(en
            .variants
            .iter()
            .enumerate()
            .filter(|(_, variant)| {
                !matches!(
                    crate::codegen::conversions::enum_variant_declaration(variant, host, Some(self.enum_features)),
                    crate::codegen::conversions::VariantDeclaration::Drop
                )
            })
            .collect())
    }

    /// The discriminant `{prefix}_..` functions read, `-1` for an absent one.
    fn discriminant(&self, en: &'a EnumDef, value: &str, optional: bool) -> Shape<String> {
        if !crate::codegen::conversions::can_generate_enum_conversion(en) {
            return Err(format!("enum `{}` has no discriminant conversion", en.name));
        }
        let mut arms: Vec<String> = self
            .variants(en)?
            .into_iter()
            .map(|(index, variant)| format!("{}.{} => {index}", en.name, variant_identifier(&variant.name)))
            .collect();
        if optional {
            arms.push("null => -1".to_string());
        }
        Ok(format!("switch ({value}) {{ {} }}", arms.join(", ")))
    }

    fn enum_encoder(&mut self, en: &'a EnumDef) -> Shape<String> {
        let name = &en.name;
        if !en.has_serde || en.serde_untagged || en.serde_tag.is_some() {
            return Err(format!("enum `{name}` does not serialize as its variant name"));
        }
        let arms: Vec<_> = self
            .variants(en)?
            .into_iter()
            .map(|(_, variant)| {
                let wire = wire_variant_value(
                    &variant.name,
                    variant.serde_rename.as_deref(),
                    en.serde_rename_all.as_deref(),
                );
                minijinja::context! { variant => variant_identifier(&variant.name), wire => dart_string(&wire) }
            })
            .collect();
        Ok(render("ffi_wire_enum.jinja", crate::alef_context! { name, arms }))
    }

    fn declare_handle(&mut self, name: &str) -> Shape<()> {
        self.declare_for_type("ffi_handle_lookup.jinja", format!("_alef{name}FromJson"), name);
        self.declare_for_type("ffi_handle_free.jinja", format!("_alef{name}Free"), name);
        Ok(())
    }

    fn declare_for_type(&mut self, template: &str, key: String, name: &str) {
        let snake = crate::codegen::naming::pascal_to_snake(name);
        let declaration = render(template, crate::alef_context! { name, prefix => self.prefix, snake });
        self.declarations.insert(key, declaration);
    }
}

fn variant_identifier(name: &str) -> String {
    public_host_identifier(Language::Dart, PublicIdentifierKind::Field, name)
}

fn dart_string(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('\'', "\\'").replace('$', "\\$");
    format!("'{escaped}'")
}

/// Define the JSON encoder and the handle constructor the wrappers call.
pub(super) fn support(content: &mut String) {
    if content.contains("_alefHandle(") {
        content.push_str(&render("ffi_handle_support.jinja", crate::alef_context! {}));
    }
    if content.contains("_alefJson(") {
        content.push_str(&render("ffi_json_support.jinja", crate::alef_context! {}));
    }
    let uses_convert = content.contains("jsonEncode(") || content.contains("jsonDecode(");
    if uses_convert && !content.contains("import 'dart:convert';") {
        *content = content.replacen("import 'dart:ffi';", "import 'dart:convert';\nimport 'dart:ffi';", 1);
    }
}
