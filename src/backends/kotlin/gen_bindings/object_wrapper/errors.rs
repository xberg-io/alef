use crate::core::ir::{ErrorDef, FieldDef};
use std::collections::BTreeSet;

use super::types::{fits_single_line, kotlin_type_with_string_imports, kotlin_zero_value};
use crate::backends::kotlin::gen_bindings::helpers::emit_kdoc_for_item;
use crate::backends::kotlin::gen_bindings::shared::{kotlin_field_name, to_lower_camel};

/// Interpolate an `#[error("...")]` template into a Kotlin string expression.
///
/// A placeholder names a field by index (`{0}`) or by name (`{provider}`, `{provider:?}`). A
/// sensitive field renders `<redacted>`. A `binding_excluded` field is not declared on the variant
/// class, so it renders `<unavailable>`, whether or not it is also sensitive. A placeholder that
/// names no field stays as written.
fn interpolate_error_message_template(template: &str, fields: &[FieldDef]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(brace) = remaining.find(['{', '}']) {
        out.push_str(&remaining[..brace]);
        let open = &remaining[brace..];
        if open.starts_with("{{") || open.starts_with("}}") {
            out.push_str(&open[..1]);
            remaining = &open[2..];
            continue;
        }
        let placeholder = open.strip_prefix('{').and_then(|inner| inner.split_once('}'));
        let resolved = placeholder.and_then(|(token, rest)| {
            let name = token.split(':').next().unwrap_or(token);
            let index = match name.parse::<usize>() {
                Ok(index) => index,
                Err(_) => fields.iter().position(|field| field.name == name)?,
            };
            Some((index, rest))
        });
        let Some((index, rest)) = resolved else {
            out.push_str(&open[..1]);
            remaining = &open[1..];
            continue;
        };
        match fields.get(index) {
            Some(field) if field.binding_excluded => out.push_str("<unavailable>"),
            Some(field) if field.sensitive => out.push_str("<redacted>"),
            field => {
                let name = field.map_or_else(
                    || format!("field{index}"),
                    |field| kotlin_field_name(&field.name, index),
                );
                let needs_braces =
                    name.starts_with('`') || rest.starts_with(|next: char| next.is_ascii_alphanumeric() || next == '_');
                if needs_braces {
                    out.push_str(&format!("${{{name}}}"));
                } else {
                    out.push_str(&format!("${name}"));
                }
            }
        }
        remaining = rest;
    }
    out.push_str(remaining);
    out
}

pub(crate) fn emit_error_type_with_imports(error: &ErrorDef, out: &mut String, imports: &mut BTreeSet<String>) {
    let open_properties: Vec<(String, String)> = error
        .methods
        .iter()
        .filter(|m| !m.sanitized)
        .map(|m| {
            (
                to_lower_camel(&m.name),
                kotlin_type_with_string_imports(&m.return_type, false, imports),
            )
        })
        .collect();
    emit_kdoc_for_item(out, &error.doc, &error.version, "");
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_sealed_class_header.jinja",
        crate::alef_context! {
            name => &error.name,
        },
    ));
    for variant in &error.variants {
        emit_error_variant(error, variant, &open_properties, out, imports);
    }
    for (prop_name, ty_str) in open_properties {
        let default = kotlin_zero_value(&ty_str);
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_open_property.jinja",
            crate::alef_context! {
                prop_name => prop_name,
                ty => ty_str,
                default => default,
            },
        ));
    }
    out.push_str("}\n");
}

fn emit_error_variant(
    error: &ErrorDef,
    variant: &crate::core::ir::ErrorVariant,
    open_properties: &[(String, String)],
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    let raw_msg = variant.message_template.as_deref().unwrap_or(&variant.name);
    if variant.is_unit {
        let message = interpolate_error_message_template(raw_msg, &[]);
        emit_object_variant(error, variant, &message, out);
        return;
    }
    let message = interpolate_error_message_template(raw_msg, &variant.fields);

    let err_field_strings = error_variant_fields(variant, open_properties, imports);
    if err_field_strings.is_empty() {
        // `data class X()` is invalid Kotlin: a data class needs at least one primary
        // constructor property. With every field excluded the variant has no payload, so
        // emit the same singleton-object shape as a unit variant.
        emit_object_variant(error, variant, &message, out);
        return;
    }

    let err_prefix = format!("data class {}", variant.name);
    let err_suffix = format!(" : {}(\"{message}\")", error.name);
    let use_single_line = fits_single_line("    ", &err_prefix, &err_field_strings, &err_suffix);

    if use_single_line {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_variant_inline.jinja",
            crate::alef_context! {
                err_prefix => err_prefix,
                fields => err_field_strings.join(", "),
                err_suffix => err_suffix,
            },
        ));
    } else {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_variant_header.jinja",
            crate::alef_context! {
                err_prefix => err_prefix,
            },
        ));
        for field_str in &err_field_strings {
            out.push_str(&crate::backends::kotlin::template_env::render(
                "error_variant_field.jinja",
                crate::alef_context! {
                    field => field_str,
                },
            ));
        }
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_variant_close_multiline.jinja",
            crate::alef_context! {
                err_suffix => err_suffix,
            },
        ));
    }
}

fn emit_object_variant(error: &ErrorDef, variant: &crate::core::ir::ErrorVariant, message: &str, out: &mut String) {
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_object_variant.jinja",
        crate::alef_context! {
            name => &variant.name,
            parent_name => &error.name,
            message => message,
        },
    ));
}

fn error_variant_fields(
    variant: &crate::core::ir::ErrorVariant,
    open_properties: &[(String, String)],
    imports: &mut BTreeSet<String>,
) -> Vec<String> {
    let mut err_field_strings: Vec<String> = Vec::with_capacity(variant.fields.len());
    for (idx, f) in variant.fields.iter().enumerate() {
        // A field-level `alef(skip)` sets `binding_excluded`; the exception data class
        // must not declare it. Keep `idx` as the field's original position: it names
        // positional fields (`field{idx}`) and is the index the message template's
        // `{n}` placeholders address, so filtering must not renumber either.
        if f.binding_excluded {
            continue;
        }
        let ty_str = kotlin_type_with_string_imports(&f.ty, f.optional, imports);
        let name = kotlin_field_name(&f.name, idx);
        // ~keep A variant field that shares a name and type with an `open val` error
        // accessor declared on the sealed base must override it, or kotlinc rejects
        // the data class ("hides member of supertype").
        let overrides_accessor = open_properties.iter().any(|(n, t)| *n == name && *t == ty_str);
        let modifier = if name == "message" || overrides_accessor {
            "override "
        } else {
            ""
        };
        err_field_strings.push(format!("{modifier}val {name}: {ty_str}"));
    }
    err_field_strings
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod errors_tests;
