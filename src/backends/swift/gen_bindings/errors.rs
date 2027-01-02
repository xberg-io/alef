use crate::backends::swift::naming::swift_rust_shim_ident as swift_case_ident;
use crate::backends::swift::type_map::SwiftMapper;
use crate::codegen::error_gen::{LastErrorFieldKind, last_error_field_kind};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ErrorDef, ErrorVariant, FieldDef, MethodDef, PrimitiveType, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::BTreeSet;

/// The Swift name of the enum for `error`: `{module_name}Error` when the Rust error is named
/// `Error`, because `public enum Error: Error` would parse as a circular raw-type binding.
pub(crate) fn swift_error_name(error: &ErrorDef, module_name: &str) -> String {
    if error.name == "Error" {
        format!("{module_name}Error")
    } else {
        error.name.clone()
    }
}

/// The introspection method whose value `field` holds, if any. ~keep
///
/// `status_code` fills any integer status field; every other method fills only the field that has
/// its name and its type. A same-named field of another type keeps its own data.
fn method_of_field<'a>(error: &'a ErrorDef, field: &FieldDef) -> Option<&'a MethodDef> {
    fn inner(ty: &TypeRef) -> &TypeRef {
        match ty {
            TypeRef::Optional(inner) => inner,
            ty => ty,
        }
    }
    error.methods.iter().find(|method| {
        if last_error_field_kind(method).is_none() {
            return false;
        }
        if method.name == "status_code" {
            return is_status_field(field)
                && matches!(inner(&field.ty), TypeRef::Primitive(p)
                    if !matches!(p, PrimitiveType::Bool | PrimitiveType::F32 | PrimitiveType::F64));
        }
        field.name == method.name && inner(&field.ty) == inner(&method.return_type)
    })
}

/// Whether `field` holds the HTTP status of its variant.
fn is_status_field(field: &FieldDef) -> bool {
    field.name == "status" || field.name == "status_code" || field.name.to_lower_camel_case() == "statusCode"
}

/// The error as the Swift enum declares it.
///
/// The Swift enum cannot call the Rust introspection methods (`status_code`, `is_transient`,
/// `error_type`, `retry_after`), so every variant without a field that holds a method's value gets
/// one: `status` for `status_code`, the method name otherwise. The error converted from the bridge
/// fills it and the computed property reads it back.
fn swift_view(error: &ErrorDef) -> ErrorDef {
    let mut view = error.clone();
    for variant in &mut view.variants {
        let has_source = variant.has_source;
        variant.fields.retain_mut(|field| {
            if !field.binding_excluded {
                return true;
            }
            // ~keep Nullable error causes shipped as Swift String? associated values. Keep
            // their case arity while transporting no value from an explicitly skipped source.
            if has_source
                && field.name == "source"
                && (field.optional || matches!(field.ty, TypeRef::Optional(_)))
                && !field.sensitive
            {
                field.ty = TypeRef::String;
                field.optional = true;
                return true;
            }
            false
        });
        // Only a synthetic method value gets a default, so that Swift can raise a case itself
        // from a message and a source. ~keep
        for field in &mut variant.fields {
            field.default = None;
        }
        for method in &error.methods {
            // Only `retry_after` has a bridge accessor for a delay: another one would make the
            // conversion drop the variant. ~keep
            let untransported = match last_error_field_kind(method) {
                None => true,
                Some(LastErrorFieldKind::DurationMillis) => method.name != "retry_after",
                Some(_) => false,
            };
            if untransported
                || variant
                    .fields
                    .iter()
                    .any(|field| method_of_field(error, field).is_some_and(|found| found.name == method.name))
            {
                continue;
            }
            variant.is_unit = false;
            let name = if method.name == "status_code" {
                "status"
            } else {
                &method.name
            };
            variant.fields.push(FieldDef {
                name: name.to_string(),
                ty: method.return_type.clone(),
                default: Some(swift_default_for_type(&method.return_type)),
                ..FieldDef::default()
            });
        }
    }
    view
}

/// One associated value of a Swift error case.
struct AssociatedValue<'a> {
    label: String,
    swift_type: String,
    /// The Rust field, or `None` for the synthetic `message` value.
    field: Option<&'a FieldDef>,
}

/// The associated values of the Swift case for `variant`, in declaration order. A variant without
/// a `message` field gets a leading `message: String`.
fn associated_values<'a>(variant: &'a ErrorVariant, mapper: &SwiftMapper) -> Vec<AssociatedValue<'a>> {
    let mut values: Vec<AssociatedValue<'a>> = Vec::with_capacity(variant.fields.len() + 1);
    let mut seen_message = false;
    let mut labels: BTreeSet<String> = BTreeSet::new();
    for (idx, f) in variant.fields.iter().enumerate() {
        let already_optional = matches!(&f.ty, TypeRef::Optional(_));
        let ty_str = mapper.map_type(&f.ty);
        let ty_with_opt = if f.optional && !already_optional {
            format!("{ty_str}?")
        } else {
            ty_str
        };
        let mut label = super::enums::swift_associated_label(&f.name, idx);
        while labels.contains(&label) {
            label = format!("{label}{idx}");
        }
        labels.insert(label.clone());
        if label == "message" {
            seen_message = true;
        }
        values.push(AssociatedValue {
            label,
            swift_type: ty_with_opt,
            field: Some(f),
        });
    }
    if !seen_message {
        values.insert(
            0,
            AssociatedValue {
                label: "message".to_string(),
                swift_type: "String".to_string(),
                field: None,
            },
        );
    }
    values
}

/// Emits a Swift `Swift.Error`-conforming `public enum` for the given `ErrorDef`.
///
/// When the Rust error type is named `Error`, Swift would parse `public enum Error: Error`
/// as a circular raw-type binding rather than protocol conformance. In that case the enum
/// is renamed to `{module_name}Error` (e.g. `SampleLanguagePackError`) to avoid the
/// clash. The protocol reference is always qualified as `Swift.Error` for clarity.
pub(super) fn emit_error(error: &ErrorDef, module_name: &str, out: &mut String, mapper: &SwiftMapper) {
    let name = swift_error_name(error, module_name);
    let source_error = error;
    let error = &swift_view(error);
    super::client::emit_doc_comment(&error.doc, "", out);
    out.push_str(&crate::backends::swift::template_env::render(
        "error_enum_header.jinja",
        crate::alef_context! {
            name => &name,
        },
    ));
    for variant in &error.variants {
        super::client::emit_doc_comment(&variant.doc, "    ", out);
        let case_name = super::enums::swift_variant_case(&variant.name);
        if variant.is_unit || variant.fields.is_empty() {
            out.push_str(&crate::backends::swift::template_env::render(
                "error_case.jinja",
                crate::alef_context! {
                    case_name => &case_name,
                },
            ));
        } else {
            let assoc: Vec<String> = associated_values(variant, mapper)
                .iter()
                .map(|value| match value.field.and_then(|field| field.default.as_deref()) {
                    Some(default) => format!("{}: {} = {default}", value.label, value.swift_type),
                    None => format!("{}: {}", value.label, value.swift_type),
                })
                .collect();
            out.push_str(&crate::backends::swift::template_env::render(
                "error_case_with_data.jinja",
                crate::alef_context! {
                    case_name => &case_name,
                    associated_values => assoc.join(", "),
                },
            ));
        }
    }
    let has_validation_variant = error
        .variants
        .iter()
        .any(|v| super::enums::swift_variant_case(&v.name) == "validation");
    if !has_validation_variant {
        out.push_str("    /// Synthetic case raised when a Rust serde unit-enum raw value cannot\n");
        out.push_str("    /// be mapped to a known Swift case during DTO unmarshaling.\n");
        out.push_str("    case validation(message: String, source: String)\n");
    }
    out.push_str("}\n");
    description::emit(error, &name, mapper, out);
    if !error.methods.is_empty() {
        out.push('\n');
        let mut properties = String::new();
        for method in &error.methods {
            let prop_name = swift_case_ident(&method.name.to_lower_camel_case());
            let return_ty = super::overloads::swift_type_name(&method.return_type);
            let default_val = swift_default_for_type(&method.return_type);
            let mut cases = String::new();
            for variant in &error.variants {
                let case_name = super::enums::swift_variant_case(&variant.name);
                let carrier = if variant.is_unit {
                    None
                } else {
                    variant.fields.iter().position(|field| {
                        method_of_field(source_error, field).is_some_and(|found| found.name == method.name)
                    })
                };
                let wildcard = if variant.is_unit || variant.fields.is_empty() {
                    String::new()
                } else {
                    let args: Vec<String> = associated_values(variant, mapper)
                        .iter()
                        .map(|value| {
                            let carries = carrier.is_some_and(|index| {
                                value
                                    .field
                                    .is_some_and(|field| std::ptr::eq(field, &variant.fields[index]))
                            });
                            let binding = if carries { "let matched" } else { "_" };
                            format!("{}: {binding}", value.label)
                        })
                        .collect();
                    format!("({})", args.join(", "))
                };
                let ret_expr = match carrier {
                    Some(index) => carried_value_expression(&variant.fields[index], &method.return_type),
                    None => default_val.clone(),
                };
                cases.push_str(&crate::backends::swift::template_env::render(
                    "swift_error_property_case.swift.jinja",
                    crate::alef_context! {
                        case_name => &case_name,
                        wildcard => &wildcard,
                        return_expression => &ret_expr,
                    },
                ));
            }
            if !has_validation_variant {
                cases.push_str(&crate::backends::swift::template_env::render(
                    "swift_error_property_case.swift.jinja",
                    crate::alef_context! {
                        case_name => "validation",
                        wildcard => "(message: _, source: _)",
                        return_expression => &default_val,
                    },
                ));
            }
            properties.push_str(&crate::backends::swift::template_env::render(
                "swift_error_property.swift.jinja",
                crate::alef_context! {
                    property_name => &prop_name,
                    return_type => &return_ty,
                    cases => cases,
                },
            ));
        }
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_error_extension.swift.jinja",
            crate::alef_context! {
                name => &name,
                properties => properties,
            },
        ));
    }
}

/// The property value read from `matched`, the associated value bound to `field`.
fn carried_value_expression(field: &FieldDef, return_type: &TypeRef) -> String {
    let returns_optional = matches!(return_type, TypeRef::Optional(_));
    let result = match return_type {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    let (held, held_optional) = match &field.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, field.optional),
    };
    let convert = matches!(result, TypeRef::Primitive(_)) && held != result;
    let target = super::overloads::swift_type_name(result);
    match (convert, held_optional) {
        (false, false) => "matched".to_string(),
        (false, true) if returns_optional => "matched".to_string(),
        (false, true) => format!("matched ?? {}", swift_default_for_type(return_type)),
        (true, false) => format!("{target}(clamping: matched)"),
        (true, true) if returns_optional => format!("matched.map {{ {target}(clamping: $0) }}"),
        (true, true) => format!(
            "matched.map {{ {target}(clamping: $0) }} ?? {}",
            swift_default_for_type(return_type)
        ),
    }
}

/// Returns the Swift zero/default literal for a given `TypeRef`.
pub(super) fn swift_default_for_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "false".to_string(),
                _ => "0".to_string(),
            }
        }
        TypeRef::String => "\"\"".to_string(),
        TypeRef::Duration => ".zero".to_string(),
        _ => "nil".to_string(),
    }
}

pub(crate) fn bridge_payload_supported(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Path | TypeRef::Char => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => bridge_payload_supported(inner),
        TypeRef::Map(key, value) => matches!(key.as_ref(), TypeRef::String) && bridge_payload_supported(value),
        _ => false,
    }
}

/// The Swift expression that gives a case value its place in a conversion from the bridge error,
/// or `None` when its payload cannot be transported without inventing data. ~keep
///
/// `message`, `status` and `retryAfterMs` are the constants the conversion reads from the bridge
/// error before its `switch`.
fn bridge_value_expression(value: &AssociatedValue<'_>, error: &ErrorDef) -> Option<String> {
    let Some(field) = value.field else {
        return Some("message".to_string());
    };
    if field.binding_excluded {
        return Some("nil".to_string());
    }
    let method = method_of_field(error, field);
    if method.is_some_and(|method| method.name == "status_code") {
        let (inner, optional) = match &field.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, field.optional),
        };
        let integer = SwiftMapper.map_type(inner);
        return Some(if optional {
            format!("status < 0 ? nil : {integer}(clamping: status)")
        } else {
            format!("{integer}(clamping: status)")
        });
    }
    if method.is_some_and(|method| method.name == "retry_after") {
        match crate::codegen::error_gen::duration_shape(&field.ty) {
            Some(crate::codegen::error_gen::DurationShape::Optional) => {
                return Some("retryAfterMs < 0 ? nil : Duration.milliseconds(retryAfterMs)".to_string());
            }
            Some(crate::codegen::error_gen::DurationShape::Bare) if field.optional => {
                return Some("retryAfterMs < 0 ? nil : Duration.milliseconds(retryAfterMs)".to_string());
            }
            Some(crate::codegen::error_gen::DurationShape::Bare) => {
                return Some("Duration.milliseconds(max(retryAfterMs, 0))".to_string());
            }
            None => {}
        }
    }
    bridge_payload_supported(&field.ty).then(|| {
        // The bridge sends a method value under `@name`, which no Rust field name can take.
        let payload_name = match method {
            Some(method) => format!("@{}", method.name),
            None => field.name.clone(),
        };
        let key = serde_json::to_string(&payload_name).expect("field names are strings");
        format!(
            "try alefBridgeErrorField(error, {key}, as: ({}).self)",
            value.swift_type
        )
    })
}

/// The Swift expression that builds the case for `variant` from the bridge error constants, or
/// `None` when a value cannot be transported without inventing data. ~keep
fn bridge_case_expression(variant: &ErrorVariant, mapper: &SwiftMapper, error: &ErrorDef) -> Option<String> {
    let case_name = super::enums::swift_variant_case(&variant.name);
    if variant.is_unit || variant.fields.is_empty() {
        return Some(format!(".{case_name}"));
    }
    let mut arguments: Vec<String> = Vec::new();
    for value in associated_values(variant, mapper) {
        arguments.push(format!("{}: {}", value.label, bridge_value_expression(&value, error)?));
    }
    Some(format!(".{case_name}({})", arguments.join(", ")))
}

/// Whether the bridge conversion of `error` builds the Swift case of the variant named `variant`.
pub(crate) fn bridge_constructs(error: &ErrorDef, variant: &str) -> bool {
    let view = swift_view(error);
    view.variants
        .iter()
        .any(|candidate| candidate.name == variant && bridge_case_expression(candidate, &SwiftMapper, &view).is_some())
}

/// Emits, for every error the bridge reports, the conversion from the error that the Rust bridge
/// throws, and the helpers that every bridged call goes through.
///
/// The conversion reads the kind, the HTTP status and the retry delay from the bridge error.
/// `alefTypedError` passes an error that is not a bridge error through unchanged.
pub(crate) fn emit_bridge_conversions(errors: &[ErrorDef], module_name: &str, out: &mut String, mapper: &SwiftMapper) {
    #[derive(serde::Serialize)]
    struct ErrorName {
        rust: String,
        swift: String,
    }
    let converted: Vec<&ErrorDef> = errors.iter().filter(|error| !error.binding_excluded).collect();
    let mut names: Vec<ErrorName> = Vec::new();
    for error in &converted {
        let name = swift_error_name(error, module_name);
        let view = swift_view(error);
        let declared_validation = view
            .variants
            .iter()
            .find(|v| super::enums::swift_variant_case(&v.name) == "validation");
        #[derive(serde::Serialize)]
        struct BridgeCase {
            name: String,
            case_name: String,
            expression: Option<String>,
        }
        let cases: Vec<BridgeCase> = view
            .variants
            .iter()
            .map(|variant| BridgeCase {
                name: variant.name.clone(),
                case_name: super::enums::swift_variant_case(&variant.name),
                expression: bridge_case_expression(variant, mapper, error),
            })
            .collect();
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_error_bridge_conversion.swift.jinja",
            crate::alef_context! {
                name => &name,
                has_throwing_case => cases.iter().any(|case| case.expression.as_deref().is_some_and(|expression| expression.contains("try "))),
                cases => &cases,
                has_validation_variant => declared_validation.is_some(),
                has_kind_method => error.methods.iter().any(|method| method.name == "kind"),
            },
        ));
        out.push('\n');
        names.push(ErrorName {
            rust: error.name.clone(),
            swift: name,
        });
    }
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_error_bridge_helpers.swift.jinja",
        crate::alef_context! {
            errors => &names,
        },
    ));
    out.push('\n');
}

pub(super) fn emit_errors(errors: &[ErrorDef], module_name: &str, out: &mut String, mapper: &SwiftMapper) {
    for error in errors {
        emit_error(error, module_name, out, mapper);
        out.push('\n');
    }
    emit_bridge_conversions(errors, module_name, out, mapper);
}

#[cfg(test)]
#[path = "errors_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "errors_duration_tests.rs"]
mod duration_tests;

#[cfg(test)]
#[path = "errors_methods_tests.rs"]
mod methods_tests;

#[path = "errors_description.rs"]
mod description;
