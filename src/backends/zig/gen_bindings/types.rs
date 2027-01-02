use crate::codegen::naming::{
    PublicIdentifierKind, pascal_to_snake, public_field_name, public_host_identifier, wire_variant_value,
};
use crate::codegen::serde_default::{OmittedDefault, omitted_default};
use crate::codegen::shared::binding_fields;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{DefaultValue, EnumDef, TypeDef, TypeRef};

use crate::backends::zig::type_map::ZigMapper;

use super::helpers::emit_cleaned_zig_doc;

/// Emit a Zig struct for an IR struct type.
///
/// `config` is threaded in only so the field identifiers can honor `[crates.zig] rename_fields`.
/// Zig struct members are the public field surface a consumer both constructs and reads by name,
/// so a configured rename that this emitter ignored would leave the consumer's `alef.toml` a
/// silent no-op rather than an error. ~keep
pub(crate) fn emit_type(
    ty: &TypeDef,
    enums: &[EnumDef],
    config: &ResolvedCrateConfig,
    out: &mut String,
) -> anyhow::Result<()> {
    emit_cleaned_zig_doc(out, &ty.doc, "");
    out.push_str(&crate::backends::zig::template_env::render(
        "type_header.jinja",
        crate::alef_context! {
            type_name => &ty.name,
        },
    ));
    for field in binding_fields(&ty.fields) {
        emit_cleaned_zig_doc(out, &field.doc, "    ");
        let ty_str = zig_field_type(&field.ty, field.optional);
        let field_default = if ty.constructor_extension_value(field).is_some() {
            let value = super::constructor_defaults::literal(field, enums).ok_or_else(|| {
                anyhow::anyhow!(
                    "Zig cannot render constructor default for {}.{} ({:?})",
                    ty.name,
                    field.name,
                    field.ty
                )
            })?;
            format!(" = {value}")
        } else {
            let default = zig_field_default(ty, field, enums);
            if default.is_empty() {
                zig_null_default(&ty_str)
            } else {
                default
            }
        };
        out.push_str(&crate::backends::zig::template_env::render(
            "type_field.jinja",
            crate::alef_context! {
                field_name => zig_field_identifier(ty, field, config),
                field_type => ty_str,
                field_default => field_default,
            },
        ));
    }
    out.push_str("};\n");
    Ok(())
}

pub(super) fn zig_enum_default(enum_def: &EnumDef, variant_ref: &str) -> Option<String> {
    let variant_name = variant_ref.rsplit_once("::").map_or(variant_ref, |(_, name)| name);
    let variant = enum_def
        .variants
        .iter()
        .find(|candidate| candidate.name == variant_name)?;
    let wire_value = wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        enum_def.serde_rename_all.as_deref(),
    );
    Some(format!(
        ".{}",
        public_host_identifier(Language::Zig, PublicIdentifierKind::EnumVariant, &wire_value)
    ))
}

/// ` = null` for an optional member, empty otherwise.
///
/// `std.json` reports `error.MissingField` for an absent key even when the member is `?T`,
/// unless the member has a default. Serde omits `None` keys on the wire, so every optional
/// member needs the default for a strict parse of that JSON to succeed.
fn zig_null_default(field_type: &str) -> String {
    if field_type.starts_with('?') {
        " = null".to_string()
    } else {
        String::new()
    }
}

fn zig_variant_field_default(field: &crate::core::ir::FieldDef, field_type: &str) -> String {
    if matches!(field.ty, TypeRef::Map(_, _)) && !field.optional && field.has_bare_serde_default() {
        " = .{}".to_string()
    } else {
        zig_null_default(field_type)
    }
}

fn zig_field_default(owner: &TypeDef, field: &crate::core::ir::FieldDef, enums: &[EnumDef]) -> String {
    zig_enum_field_default(field, enums)
        .or_else(|| zig_serde_default(owner, field, enums))
        .or_else(|| zig_empty_map_default(owner, field))
        .map_or_else(String::new, |value| format!(" = {value}"))
}

fn zig_enum_field_default(field: &crate::core::ir::FieldDef, enums: &[EnumDef]) -> Option<String> {
    if !field.has_bare_serde_enum_default() {
        return None;
    }
    let Some(DefaultValue::EnumVariant(variant_ref)) = field.typed_default.as_ref() else {
        return None;
    };
    let TypeRef::Named(enum_name) = &field.ty else {
        return None;
    };
    let enum_def = enums.iter().find(|candidate| candidate.name == *enum_name)?;
    zig_enum_default(enum_def, variant_ref)
}

/// The value serde gives the field when its key is absent, when Zig can spell it.
///
/// An optional member keeps its `null`: serde omits `None` keys, so any other default would be read
/// back from a payload that means `None`. ~keep
fn zig_serde_default(owner: &TypeDef, field: &crate::core::ir::FieldDef, enums: &[EnumDef]) -> Option<String> {
    if field.optional {
        return None;
    }
    let value = if owner.has_default {
        default_impl_owner_value(owner, field)?
    } else {
        match omitted_default(owner, field)? {
            OmittedDefault::Trait => &DefaultValue::Empty,
            OmittedDefault::Value(value) => value,
            OmittedDefault::Call(_) => return None,
        }
    };
    if *value == DefaultValue::Empty && owner.serde_deserialization.nonzero_newtype_fields.contains(&field.name) {
        return None;
    }
    super::constructor_defaults::render(&field.ty, value, enums)
}

/// [`omitted_default`] for a struct that implements `Default`.
///
/// A bare field-level `#[serde(default)]` is the field type's own default, and a `default = "path"`
/// field takes what that function returns, never what `Default` gives. A container-level default
/// gives the value of `Default`. ~keep
fn default_impl_owner_value<'a>(owner: &'a TypeDef, field: &'a crate::core::ir::FieldDef) -> Option<&'a DefaultValue> {
    if field.binding_excluded || field.sanitized {
        None
    } else if field.has_bare_serde_default() {
        Some(&DefaultValue::Empty)
    } else if field.default.is_some() {
        owner.serde_deserialization.path_default_values.get(&field.name)
    } else if owner.serde_container_default {
        field.typed_default.as_ref()
    } else {
        None
    }
}

/// `.{}` for a map serde reads as empty when its key is absent.
///
/// [`zig_serde_default`] skips a sanitized map, but serde still accepts an omitted map there, and a
/// map is often dropped from the wire by `skip_serializing_if`. ~keep
fn zig_empty_map_default(owner: &TypeDef, field: &crate::core::ir::FieldDef) -> Option<String> {
    let filled_by_container = owner.serde_container_default && matches!(field.typed_default, Some(DefaultValue::Empty));
    let is_map = matches!(field.ty, TypeRef::Map(_, _));
    (is_map && !field.optional && (field.has_bare_serde_default() || filled_by_container)).then(|| ".{}".to_string())
}

/// Resolve a Zig struct member identifier, applying `[crates.zig] rename_fields` before casing.
///
/// Enum payload struct members deliberately do not go through here: `rename_fields` is keyed
/// `"TypeName.field_name"`, and an enum variant's payload has no unambiguous `TypeName` to key
/// on, so a lookup would silently miss rather than rename. ~keep
fn zig_field_identifier(ty: &TypeDef, field: &crate::core::ir::FieldDef, config: &ResolvedCrateConfig) -> String {
    let renamed = config.resolve_field_name(Language::Zig, &ty.name, &field.name);
    public_field_name(Language::Zig, &field.name, renamed.as_deref())
}

pub(crate) fn emit_enum(en: &EnumDef, out: &mut String) {
    emit_cleaned_zig_doc(out, &en.doc, "");
    let all_unit = en.variants.iter().all(|v| v.fields.is_empty());
    if all_unit {
        out.push_str(&crate::backends::zig::template_env::render(
            "enum_unit_header.jinja",
            crate::alef_context! {
                enum_name => &en.name,
            },
        ));
        for variant in &en.variants {
            emit_cleaned_zig_doc(out, &variant.doc, "    ");
            let tag_value = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            out.push_str(&crate::backends::zig::template_env::render(
                "enum_unit_variant.jinja",
                crate::alef_context! {
                    variant_name => public_host_identifier(Language::Zig, PublicIdentifierKind::EnumVariant, &tag_value),
                },
            ));
        }
        out.push_str("};\n");
    } else {
        out.push_str(&crate::backends::zig::template_env::render(
            "enum_tagged_header.jinja",
            crate::alef_context! {
                enum_name => &en.name,
            },
        ));
        for variant in &en.variants {
            emit_cleaned_zig_doc(out, &variant.doc, "    ");
            let tag_value = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            let tag = public_host_identifier(Language::Zig, PublicIdentifierKind::EnumVariant, &tag_value);
            if variant.fields.is_empty() {
                out.push_str(&crate::backends::zig::template_env::render(
                    "enum_variant_void.jinja",
                    crate::alef_context! {
                        tag => &tag,
                    },
                ));
            } else if variant.fields.len() == 1 {
                let ty_str = zig_field_type(&variant.fields[0].ty, variant.fields[0].optional);
                out.push_str(&crate::backends::zig::template_env::render(
                    "enum_variant_single.jinja",
                    crate::alef_context! {
                        tag => &tag,
                        type_str => ty_str,
                    },
                ));
            } else {
                out.push_str(&crate::backends::zig::template_env::render(
                    "enum_variant_struct_header.jinja",
                    crate::alef_context! {
                        tag => &tag,
                    },
                ));
                for f in &variant.fields {
                    let name = if f.name.is_empty() {
                        "value".into()
                    } else {
                        public_host_identifier(Language::Zig, PublicIdentifierKind::Field, &f.name)
                    };
                    let ty_str = zig_field_type(&f.ty, f.optional);
                    out.push_str(&crate::backends::zig::template_env::render(
                        "enum_variant_struct_field.jinja",
                        crate::alef_context! {
                            field_name => name,
                            field_default => zig_variant_field_default(f, &ty_str),
                            field_type => ty_str,
                        },
                    ));
                }
                out.push_str("    },\n");
            }
        }
        out.push_str("};\n");
    }
}

pub(crate) fn zig_field_type(ty: &TypeRef, optional: bool) -> String {
    let mapper = ZigMapper;
    let inner = mapper.map_type(ty);
    if optional && !inner.starts_with('?') {
        format!("?{inner}")
    } else {
        inner
    }
}

pub(crate) fn c_symbol_component(name: &str) -> String {
    pascal_to_snake(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{EnumVariant, FieldDef};

    #[test]
    fn bare_enum_default_is_emitted_without_defaulting_required_sibling() {
        let typ = TypeDef {
            name: "CaptioningConfig".to_string(),
            fields: vec![
                FieldDef {
                    name: "llm".to_string(),
                    ty: TypeRef::Named("LlmConfig".to_string()),
                    ..Default::default()
                },
                FieldDef {
                    name: "alt_text".to_string(),
                    ty: TypeRef::Named("CaptionAltTextMode".to_string()),
                    default: Some("/* serde(default) */".to_string()),
                    typed_default: Some(DefaultValue::EnumVariant("Preserve".to_string())),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let enums = [EnumDef {
            name: "CaptionAltTextMode".to_string(),
            serde_rename_all: Some("snake_case".to_string()),
            variants: vec![EnumVariant {
                name: "Preserve".to_string(),
                is_default: true,
                ..Default::default()
            }],
            ..Default::default()
        }];
        let mut out = String::new();
        emit_type(&typ, &enums, &ResolvedCrateConfig::default(), &mut out).unwrap();

        assert!(out.contains("llm: LlmConfig,"), "{out}");
        assert!(!out.contains("llm: LlmConfig ="), "{out}");
        assert!(out.contains("alt_text: CaptionAltTextMode = .preserve,"), "{out}");
    }

    #[test]
    fn non_enum_bare_default_preserves_required_field_shape() {
        let typ = TypeDef {
            name: "OcrPipelineConfig".to_string(),
            fields: vec![FieldDef {
                name: "quality_thresholds".to_string(),
                ty: TypeRef::Named("OcrQualityThresholds".to_string()),
                default: Some("/* serde(default) */".to_string()),
                typed_default: Some(DefaultValue::Empty),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut out = String::new();
        emit_type(&typ, &[], &ResolvedCrateConfig::default(), &mut out).unwrap();

        let control = TypeDef {
            name: "OcrPipelineConfig".to_string(),
            fields: vec![FieldDef {
                name: "quality_thresholds".to_string(),
                ty: TypeRef::Named("OcrQualityThresholds".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut control_out = String::new();
        emit_type(&control, &[], &ResolvedCrateConfig::default(), &mut control_out).unwrap();

        assert_eq!(out, control_out);
        assert!(out.contains("quality_thresholds: OcrQualityThresholds,"), "{out}");
        assert!(!out.contains("quality_thresholds: OcrQualityThresholds ="), "{out}");
    }
}
