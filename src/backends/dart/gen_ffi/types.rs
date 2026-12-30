use crate::codegen::naming::{PublicIdentifierKind, public_field_name, public_host_identifier};
use crate::codegen::shared::binding_fields;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{EnumDef, FieldDef, TypeDef};

use super::type_map::dart_type;
use crate::backends::dart::field_defaults::{FieldDefault, FieldDefaults, Surface};
use crate::backends::dart::template_env;

/// The Dart type of `Vec<u8>`.
pub(super) const BYTES_TYPE: &str = "Uint8List";

/// The default of the argument of `field`: the recorded Rust one, else that of a constructor
/// extension, as a constant or, for a `BigInt`, a fallback.
fn default_of(ty: &TypeDef, field: &FieldDef, field_defaults: Option<&FieldDefaults<'_>>) -> Option<FieldDefault> {
    if let Some(default) = field_defaults.and_then(|defaults| defaults.default_for(ty, field)) {
        return Some(default);
    }
    ty.constructor_extension_value(field)?;
    super::super::constructor_defaults::literal(field, Surface::Ffi)
        .map(FieldDefault::Const)
        .or_else(|| super::super::constructor_defaults::fallback(field, Surface::Ffi).map(FieldDefault::Dart))
}

/// Emit a Dart class for a struct-style type.
///
/// For types with no fields (opaque handles), the class wraps an opaque
/// `Pointer<Void>`. For value types with fields, fields are Dart-typed
/// and the class is annotated with `@freezed` to enable copyWith, toJson,
/// value equality, and hashCode generation via build_runner.
pub(super) fn emit_type(
    ty: &TypeDef,
    config: &ResolvedCrateConfig,
    field_defaults: Option<&FieldDefaults<'_>>,
    out: &mut String,
) {
    if !ty.doc.is_empty() {
        let doc_lines: Vec<String> = ty.doc.lines().map(ToString::to_string).collect();
        out.push_str(&template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }

    if ty.fields.is_empty() || ty.is_opaque {
        emit_opaque_handle_class(ty, out);
        return;
    }

    let visible_fields: Vec<_> = binding_fields(&ty.fields).collect();

    let defaults: Vec<_> = visible_fields
        .iter()
        .map(|field| default_of(ty, field, field_defaults))
        .collect();

    let holds_bytes = visible_fields
        .iter()
        .any(|field| dart_type(&field.ty, field.optional).contains(BYTES_TYPE));

    // A redirecting `const factory` cannot evaluate a fallback, so such a class is written out.
    if defaults
        .iter()
        .any(|default| matches!(default, Some(FieldDefault::Dart(_))))
    {
        emit_fallback_class(ty, &visible_fields, &defaults, holds_bytes, config, out);
    } else if visible_fields.len() == 1 && !ty.is_constructor_extension(visible_fields[0]) && defaults[0].is_none() {
        // The single-field template is the `required` shape; a defaulted field takes the general one.
        let field = visible_fields[0];
        let ty_str = dart_type(&field.ty, field.optional);
        let name = dart_field_identifier(ty, field, config);
        out.push_str(&template_env::render(
            "freezed_class_single_param.jinja",
            crate::alef_context! {
                name => ty.name.as_str(),
                param_name => name.as_str(),
                ty_str => ty_str,
                holds_bytes => holds_bytes,
            },
        ));
    } else {
        out.push_str(&template_env::render(
            "freezed_class_open.jinja",
            crate::alef_context! {
                name => ty.name.as_str(),
                holds_bytes => holds_bytes,
            },
        ));
        for (field, default) in visible_fields.iter().zip(defaults) {
            let ty_str = dart_type(&field.ty, field.optional);
            let name = dart_field_identifier(ty, field, config);
            emit_field_doc(field, out);
            let default_value = match default {
                Some(FieldDefault::Const(value)) => Some(value),
                _ => None,
            };
            out.push_str(&template_env::render(
                "freezed_required_param.jinja",
                crate::alef_context! {
                    ty_str => ty_str,
                    name => name.as_str(),
                    default_value => default_value,
                },
            ));
        }
        out.push_str(&template_env::render(
            "freezed_constructor_close.jinja",
            crate::alef_context! {
                name => ty.name.as_str(),
            },
        ));
    }
}

fn emit_field_doc(field: &FieldDef, out: &mut String) {
    if field.doc.is_empty() {
        return;
    }
    let doc_lines: Vec<String> = field.doc.lines().map(ToString::to_string).collect();
    out.push_str(&template_env::render(
        "doc_comment.jinja",
        crate::alef_context! {
            indent => "    ",
            lines => doc_lines,
        },
    ));
}

/// Emit a `@freezed` class with a written-out constructor, so an omitted argument can take a value
/// Dart has no constant for.
fn emit_fallback_class(
    ty: &TypeDef,
    fields: &[&FieldDef],
    defaults: &[Option<FieldDefault>],
    holds_bytes: bool,
    config: &ResolvedCrateConfig,
    out: &mut String,
) {
    let mut parameters = Vec::new();
    let mut initializers = Vec::new();
    let mut declarations = String::new();
    for (field, default) in fields.iter().zip(defaults) {
        let ty_str = dart_type(&field.ty, field.optional);
        let name = dart_field_identifier(ty, field, config);
        parameters.push(match default {
            Some(FieldDefault::Const(value)) => format!("this.{name} = {value}"),
            Some(FieldDefault::Dart(value)) => {
                initializers.push(format!("{name} = {name} ?? {value}"));
                // An optional field's type is nullable already.
                format!("{}? {name}", ty_str.trim_end_matches('?'))
            }
            Some(FieldDefault::Rust) | None => format!("required this.{name}"),
        });
        emit_field_doc(field, &mut declarations);
        declarations.push_str(&format!("  @override\n  final {ty_str} {name};\n"));
    }
    out.push_str(&template_env::render(
        "freezed_fallback_class.jinja",
        crate::alef_context! {
            name => ty.name.as_str(),
            parameters => parameters,
            initializers => initializers,
            declarations => declarations,
            holds_bytes => holds_bytes,
        },
    ));
}

/// Emit the opaque-handle class shape: a `Pointer<Void>`-wrapping Dart class with a
/// single `_ptr` field constructor, used for types with no bindable fields.
fn emit_opaque_handle_class(ty: &TypeDef, out: &mut String) {
    out.push_str(&template_env::render(
        "class_open.jinja",
        crate::alef_context! {
            name => ty.name.as_str(),
        },
    ));
    out.push_str("  final Pointer<Void> _ptr;\n");
    out.push_str(&template_env::render(
        "single_param_constructor.jinja",
        crate::alef_context! {
            name => ty.name.as_str(),
            param_name => "_ptr",
        },
    ));
    out.push_str(&template_env::render("class_close.jinja", crate::alef_context! {}));
}

/// The variants this Dart enum may advertise: the ones the FFI crate's
/// `{prefix}_{enum}_from_i32` / `_from_str` validators actually accept.
///
/// `codegen::conversions::enum_variant_declaration` is the authority
/// `ffi::gen_bindings::types::declared_variant_indices` filters those validators with, so asking
/// it here is what keeps this Dart declaration from advertising a case the linked native library
/// rejects. A HOST-owned cfg-gated variant resolves to `Keep { cfg: Some(_) }`, which the FFI
/// validator also treats as kept -- dropping it here instead (what `with_cfg_filtered_deep` does
/// for go/java/kotlin/csharp/zig, which filter their own surface rather than mirror the
/// validator's) would trade this over-exposure for an under-exposure. ~keep
fn declared_variants<'a>(
    en: &'a EnumDef,
    host_crate_name: &str,
    configured_features: Option<&std::collections::HashSet<&str>>,
) -> Vec<&'a crate::core::ir::EnumVariant> {
    let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(host_crate_name, &en.rust_path);
    en.variants
        .iter()
        .filter(|variant| {
            !matches!(
                crate::codegen::conversions::enum_variant_declaration(variant, is_host_enum, configured_features),
                crate::codegen::conversions::VariantDeclaration::Drop
            )
        })
        .collect()
}

/// Emit a Dart enum (unit variants only in FFI mode).
///
/// Data variants (tagged unions) cannot be expressed ergonomically via
/// `dart:ffi` since C has no stable tagged-union ABI. Non-unit variants
/// emit an unsupported comment and are skipped.
/// Resolve a `@freezed` constructor parameter name, applying `[crates.dart] rename_fields`.
///
/// `public_field_name`'s third argument was previously hardcoded `None`, which made the seam
/// look wired while silently discarding every configured rename. A `@freezed` named parameter
/// is simultaneously the class's public property, so this one identifier is the whole Dart FFI
/// field surface. ~keep
fn dart_field_identifier(ty: &TypeDef, field: &FieldDef, config: &ResolvedCrateConfig) -> String {
    let renamed = config.resolve_field_name(Language::Dart, &ty.name, &field.name);
    public_field_name(Language::Dart, &field.name, renamed.as_deref())
}

pub(super) fn emit_enum(
    en: &EnumDef,
    host_crate_name: &str,
    configured_features: Option<&std::collections::HashSet<&str>>,
    out: &mut String,
) {
    if !en.doc.is_empty() {
        let doc_lines: Vec<String> = en.doc.lines().map(ToString::to_string).collect();
        out.push_str(&template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }

    let declared = declared_variants(en, host_crate_name, configured_features);
    let all_unit = en.variants.iter().all(|v| v.fields.is_empty());
    if all_unit {
        out.push_str(&template_env::render(
            "enum_header.jinja",
            crate::alef_context! {
                name => en.name.as_str(),
            },
        ));
        let count = declared.len();
        for (idx, variant) in declared.iter().enumerate() {
            if !variant.doc.is_empty() {
                let doc_lines: Vec<String> = variant.doc.lines().map(ToString::to_string).collect();
                out.push_str(&template_env::render(
                    "doc_comment.jinja",
                    crate::alef_context! {
                        indent => "  ",
                        lines => doc_lines,
                    },
                ));
            }
            let vname = public_host_identifier(Language::Dart, PublicIdentifierKind::Field, &variant.name);
            let suffix = if idx + 1 == count { ";" } else { "," };
            out.push_str(&template_env::render(
                "enum_unit_variant.jinja",
                crate::alef_context! {
                    vname => vname.as_str(),
                    suffix => suffix,
                },
            ));
        }
        out.push_str(&template_env::render("enum_close.jinja", crate::alef_context! {}));
    } else {
        out.push_str(&template_env::render(
            "enum_data_variants_todo.jinja",
            crate::alef_context! {
                name => en.name.as_str(),
            },
        ));
        out.push_str(&template_env::render(
            "enum_header.jinja",
            crate::alef_context! {
                name => en.name.as_str(),
            },
        ));
        let count = declared.len();
        for (idx, variant) in declared.iter().enumerate() {
            let vname = public_host_identifier(Language::Dart, PublicIdentifierKind::Field, &variant.name);
            let suffix = if idx + 1 == count { ";" } else { "," };
            out.push_str(&template_env::render(
                "enum_unit_variant.jinja",
                crate::alef_context! {
                    vname => vname.as_str(),
                    suffix => suffix,
                },
            ));
        }
        out.push_str(&template_env::render("enum_close.jinja", crate::alef_context! {}));
    }
}
