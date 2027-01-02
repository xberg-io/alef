use crate::codegen::error_gen::carried_error_field;
use crate::core::ir::{ErrorDef, ErrorVariant, FieldDef, MethodDef, PrimitiveType, TypeRef};
use ahash::AHashSet;
use std::collections::BTreeSet;

use super::types::{fits_single_line, kotlin_type_with_string_imports, kotlin_zero_value};
use crate::backends::kotlin::gen_bindings::helpers::emit_kdoc_for_item;
use crate::backends::kotlin::gen_bindings::shared::{kotlin_field_name, to_lower_camel};

/// Interpolate an `#[error("...")]` template into a Kotlin string expression.
///
/// A placeholder names a field by index (`{0}`) or by name (`{provider}`, `{provider:?}`). A
/// sensitive field renders `<redacted>`. A `binding_excluded` field is not declared on the variant
/// class, so it renders `<unavailable>`, whether or not it is also sensitive. A placeholder that
/// names no field stays as written. The text around the placeholders is escaped for the literal.
pub(crate) fn interpolate_error_message_template(template: &str, fields: &[FieldDef], names: &[String]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut remaining = template;
    while let Some(brace) = remaining.find(['{', '}']) {
        push_literal(&mut out, &remaining[..brace]);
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
            _ => {
                let name = names.get(index).cloned().unwrap_or_else(|| format!("field{index}"));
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
    push_literal(&mut out, remaining);
    out
}

/// Appends `text` to the body of a Kotlin string literal, where `$` would start a template.
fn push_literal(out: &mut String, text: &str) {
    for character in text.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '$' => out.push_str("\\$"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
}

/// The Kotlin Android bridge exception the error classes extend, so that the native layer can
/// throw them.
pub(crate) struct NativeThrow<'a> {
    pub(crate) exception_class: &'a str,
    /// The types whose values the native layer can serialize.
    pub(crate) serde_types: &'a AHashSet<&'a str>,
}

pub(crate) fn emit_error_type_with_imports(error: &ErrorDef, out: &mut String, imports: &mut BTreeSet<String>) {
    emit_error_class(error, None, out, imports);
}

/// A method value the native layer passes beside the variant fields.
struct ExtraValue {
    method: String,
    /// Whether the JSON holds whole milliseconds.
    millis: bool,
}

/// One `open val` of the sealed class, reading an introspection method's value.
struct Property {
    name: String,
    ty: String,
    /// The Rust method the factory sets the property from, when the constructor does not take it.
    field: Option<ExtraValue>,
    /// The expression that reads the value the native layer carried, when it carries one.
    getter: Option<String>,
}

pub(crate) fn emit_error_class(
    error: &ErrorDef,
    native: Option<&NativeThrow<'_>>,
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    let properties: Vec<Property> = error
        .methods
        .iter()
        .filter(|m| !m.sanitized)
        .map(|m| {
            let carried = native.and_then(|_| carried_value(error, &m.name));
            // A value read from the native layer has to hold what the Rust type holds. ~keep
            let declared = match &carried {
                Some(_) => widen_unsigned(&m.return_type),
                None => m.return_type.clone(),
            };
            let ty = kotlin_type_with_string_imports(&declared, false, imports);
            let mut name = to_lower_camel(&m.name);
            let mut getter = None;
            if native.is_some() {
                if carried.is_none() {
                    getter = native_getter(m, &ty, imports);
                }
                if getter.is_none() && base_member_type(&name).is_some() {
                    name.push_str("Value");
                }
            }
            Property {
                name,
                ty,
                getter,
                field: carried,
            }
        })
        .collect();
    if native.is_some() {
        // The factory's statements live in this file.
        carried_assignments(error, imports);
    }
    emit_kdoc_for_item(out, &error.doc, &error.version, "");
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_sealed_class_header.jinja",
        crate::alef_context! {
            name => &error.name,
            base => native.map_or("Exception", |native| native.exception_class),
            thrown => native.is_some(),
        },
    ));
    for variant in &error.variants {
        emit_error_variant(error, variant, native, &properties, out, imports);
    }
    for property in properties {
        // The general zero of a `Duration` is `null`, which the non-null type rejects. ~keep
        let default = match property.ty.as_str() {
            "Duration" => "Duration.ZERO".to_string(),
            ty => kotlin_zero_value(ty).to_string(),
        };
        out.push_str(&crate::backends::kotlin::template_env::render(
            "error_open_property.jinja",
            crate::alef_context! {
                is_override => base_member_type(&property.name).is_some() && native.is_some(),
                assigned => property.field.is_some(),
                prop_name => property.name,
                ty => property.ty,
                initializer => property.getter.map_or_else(
                    || format!("= {default}"),
                    |getter| format!("get() = {getter}"),
                ),
            },
        ));
    }
    out.push_str("}\n");
}

/// How the method `name` of `error` crosses beside the variant fields, if it does.
fn carried_value(error: &ErrorDef, name: &str) -> Option<ExtraValue> {
    crate::codegen::error_gen::jni_extra_error_methods(error)
        .into_iter()
        .find(|(method, _)| method.name == name)
        .map(|(method, kind)| ExtraValue {
            method: method.name.clone(),
            millis: kind == crate::codegen::error_gen::LastErrorFieldKind::DurationMillis,
        })
}

/// The statements the factory runs on a built variant to set the values of its extra methods.
fn carried_assignments(error: &ErrorDef, imports: &mut BTreeSet<String>) -> Vec<String> {
    crate::codegen::error_gen::jni_extra_error_methods(error)
        .into_iter()
        .filter_map(|(method, _)| carried_value(error, &method.name))
        .map(|value| {
            let mut name = to_lower_camel(&value.method);
            if base_member_type(&name).is_some() {
                name.push_str("Value");
            }
            let read = format!("nativeErrorField(values, \"@{}\")", value.method);
            if !value.millis {
                return format!("it.{name} = {read}");
            }
            imports.insert("import kotlin.time.DurationUnit".to_string());
            imports.insert("import kotlin.time.toDuration".to_string());
            let delay = format!(
                "nativeErrorField<Long?>(values, \"@{}\")?.toDuration(DurationUnit.MILLISECONDS)",
                value.method
            );
            let optional = error
                .methods
                .iter()
                .any(|method| method.name == value.method && matches!(method.return_type, TypeRef::Optional(_)));
            if optional {
                format!("it.{name} = {delay}")
            } else {
                format!("it.{name} = {delay} ?: Duration.ZERO")
            }
        })
        .collect()
}

/// The type, without `?`, of a member the bridge exception already has.
fn base_member_type(name: &str) -> Option<&'static str> {
    match name {
        "kind" | "errorType" => Some("String"),
        "status" => Some("Int"),
        "retryAfterMs" => Some("Long"),
        "isTransient" => Some("Boolean"),
        "cause" => Some("Throwable"),
        _ => None,
    }
}

/// How the property of `method` reads the bridge exception, for the methods the native layer
/// carries.
fn native_getter(method: &MethodDef, ty: &str, imports: &mut BTreeSet<String>) -> Option<String> {
    match (method.name.as_str(), ty) {
        ("status_code", "Int") => Some("status ?: 0".to_string()),
        ("status_code", "Byte" | "Short") => Some(format!("status?.to{ty}() ?: 0")),
        ("status_code", "Long") => Some("status?.toLong() ?: 0L".to_string()),
        ("is_transient", "Boolean") => Some("super.isTransient ?: false".to_string()),
        ("error_type", "String") => Some("super.errorType ?: \"\"".to_string()),
        ("retry_after", "Duration" | "Duration?") => {
            imports.insert("import kotlin.time.DurationUnit".to_string());
            imports.insert("import kotlin.time.toDuration".to_string());
            let delay = "retryAfterMs?.toDuration(DurationUnit.MILLISECONDS)";
            Some(if ty.ends_with('?') {
                delay.to_string()
            } else {
                format!("{delay} ?: Duration.ZERO")
            })
        }
        _ => None,
    }
}

/// Whether a method of `error` supplies the bridge exception member `name`.
fn supplies_member(error: &ErrorDef, name: &str) -> bool {
    let method = match name {
        "status" => "status_code",
        "isTransient" => "is_transient",
        "errorType" => "error_type",
        "retryAfterMs" => "retry_after",
        _ => return false,
    };
    error.methods.iter().any(|m| !m.sanitized && m.name == method)
}

/// The signed type that holds every value of an unsigned one: Kotlin reads a `u16` of 50000 as an
/// overflow of `Short`. A `u64` stays a `Long`, which the native layer saturates.
fn widen_unsigned(ty: &TypeRef) -> TypeRef {
    let wrap = |inner: &TypeRef| Box::new(widen_unsigned(inner));
    match ty {
        TypeRef::Primitive(PrimitiveType::U8) => TypeRef::Primitive(PrimitiveType::I16),
        TypeRef::Primitive(PrimitiveType::U16) => TypeRef::Primitive(PrimitiveType::I32),
        TypeRef::Primitive(PrimitiveType::U32) => TypeRef::Primitive(PrimitiveType::I64),
        TypeRef::Optional(inner) => TypeRef::Optional(wrap(inner)),
        TypeRef::Vec(inner) => TypeRef::Vec(wrap(inner)),
        TypeRef::Map(key, value) => TypeRef::Map(wrap(key), wrap(value)),
        ty => ty.clone(),
    }
}

/// One constructor property of a variant class.
struct VariantProperty {
    name: String,
    ty: String,
    is_override: bool,
}

/// The constructor property of each field, `None` for a field the class does not declare.
///
/// A field-level `alef(skip)` sets `binding_excluded`. The index stays the field's original
/// position: it names positional fields (`field{idx}`) and is the one the message template's
/// `{n}` placeholders address.
fn variant_properties(
    error: &ErrorDef,
    variant: &ErrorVariant,
    native: Option<&NativeThrow<'_>>,
    properties: &[Property],
    imports: &mut BTreeSet<String>,
) -> Vec<Option<VariantProperty>> {
    let whole_message = variant.message_template.as_deref() == Some("{message}");
    variant
        .fields
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            if f.binding_excluded {
                return None;
            }
            let crosses = native.is_none_or(|native| carried_error_field(variant, f, native.serde_types).is_some());
            let declared_ty = match native {
                Some(_) => widen_unsigned(&f.ty),
                None => f.ty.clone(),
            };
            // A value the native layer does not carry is `null`, never a made-up one. ~keep
            let mut ty = kotlin_type_with_string_imports(&declared_ty, f.optional || !crosses, imports);
            let mut name = kotlin_field_name(&f.name, idx);
            // ~keep A variant field that shares a name and type with an `open val` error
            // accessor declared on the sealed base must override it, or kotlinc rejects
            // the data class ("hides member of supertype").
            let accessor = properties.iter().find(|property| property.name == name);
            let mut is_override = accessor.is_some_and(|property| property.ty == ty) || name == "message";
            // A thrown exception's `message` is the core error's whole text. A field of that name
            // keeps it only when the two are the same value. ~keep
            if native.is_some() && name == "message" {
                if !(crosses && whole_message) {
                    name.push_str("Value");
                    is_override = false;
                }
            } else if native.is_some() {
                // A value a Rust method supplies is the method's, never a same-named field's. ~keep
                let supplied = accessor.is_some_and(|property| property.getter.is_some() || property.field.is_some())
                    || supplies_member(error, &name);
                let member = base_member_type(&name);
                if !supplied && accessor.is_none() {
                    let widened = match (member, ty.trim_end_matches('?')) {
                        (Some("Int"), "Byte" | "Short") => Some("Int"),
                        (Some("Long"), "Byte" | "Short" | "Int") => Some("Long"),
                        _ => None,
                    };
                    if let Some(wide) = widened {
                        ty = ty.replace(ty.trim_end_matches('?'), wide);
                    }
                    // `kind` is the variant's name, which no field stands in for. ~keep
                    is_override = name != "kind" && member.is_some_and(|member| member == ty.trim_end_matches('?'));
                }
                if supplied || (!is_override && (accessor.is_some() || member.is_some())) {
                    name.push_str("Value");
                    is_override = false;
                }
            }
            // A field would hide `Throwable.cause`. A thrown class settles its names above. ~keep
            if native.is_none() && name == "cause" {
                name.push_str("Value");
                is_override = false;
            }
            Some(VariantProperty { name, ty, is_override })
        })
        .collect()
}

fn emit_error_variant(
    error: &ErrorDef,
    variant: &ErrorVariant,
    native: Option<&NativeThrow<'_>>,
    properties: &[Property],
    out: &mut String,
    imports: &mut BTreeSet<String>,
) {
    let raw_msg = variant.message_template.as_deref().unwrap_or(&variant.name);
    let declared = if variant.is_unit {
        Vec::new()
    } else {
        variant_properties(error, variant, native, properties, imports)
    };
    let fields: &[FieldDef] = if variant.is_unit { &[] } else { &variant.fields };
    let names: Vec<String> = declared
        .iter()
        .map(|property| {
            property
                .as_ref()
                .map_or_else(String::new, |property| property.name.clone())
        })
        .collect();
    let message = interpolate_error_message_template(raw_msg, fields, &names);

    let err_field_strings: Vec<String> = declared
        .iter()
        .flatten()
        .map(|property| {
            let modifier = if property.is_override { "override " } else { "" };
            format!("{modifier}val {}: {}", property.name, property.ty)
        })
        .collect();
    if err_field_strings.is_empty() {
        // `data class X()` is invalid Kotlin: a data class needs at least one primary
        // constructor property. With every field excluded the variant has no payload, so
        // emit the same shape as a unit variant.
        emit_payloadless_variant(error, variant, &message, native.is_some(), out);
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

/// A thrown exception carries its own stack trace and native values, so a class the native layer
/// throws cannot be a singleton `object`.
fn emit_payloadless_variant(error: &ErrorDef, variant: &ErrorVariant, message: &str, thrown: bool, out: &mut String) {
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_object_variant.jinja",
        crate::alef_context! {
            keyword => if thrown { "class" } else { "object" },
            name => &variant.name,
            parent_name => &error.name,
            message => message,
        },
    ));
}

/// The function that builds the variant the native layer names, from the fields it carried.
///
/// `mapper` is the shared Jackson mapper object that decodes them.
pub(crate) fn emit_error_factory(error: &ErrorDef, native: &NativeThrow<'_>, mapper: &str, out: &mut String) {
    // The class declaration already imports what these statements name. ~keep
    let assignments = carried_assignments(error, &mut BTreeSet::new());
    let mut reads_fields = !assignments.is_empty();
    let arms: Vec<minijinja::Value> = error
        .variants
        .iter()
        .map(|variant| {
            let arguments: Vec<String> = variant
                .fields
                .iter()
                .filter(|field| !variant.is_unit && !field.binding_excluded)
                .map(|field| {
                    if carried_error_field(variant, field, native.serde_types).is_some() {
                        reads_fields = true;
                        format!("nativeErrorField(values, \"{}\")", field.name)
                    } else {
                        "null".to_string()
                    }
                })
                .collect();
            crate::alef_context! { name => &variant.name, arguments => arguments }
        })
        .collect();
    out.push_str(&crate::backends::kotlin::template_env::render(
        "error_native_factory.jinja",
        crate::alef_context! {
            function => error_factory_name(error),
            name => &error.name,
            mapper => reads_fields.then_some(mapper),
            arms => arms,
            assignments => assignments,
        },
    ));
}

/// The name of the [`emit_error_factory`] function of `error`.
pub(crate) fn error_factory_name(error: &ErrorDef) -> String {
    format!("{}FromNative", to_lower_camel(&error.name))
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod errors_tests;
